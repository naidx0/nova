//! People's default colours. A person with no photo wears one of the twelve colours the Pilots wear, picked from who
//! they are and kept apart from everyone else in the workspace ([`nova_kit::marks::person_colour`]), with the initials
//! in the Pilots' dark eye ink; a person stays a disc, so they read apart from a Pilot's shape.
//!
//! The roster the colours are kept apart in is the workspace's people in the order they joined: the sample's by
//! default, the store's once the real app lists them ([`set_roster`]).
//!
//! You set your own face (`pages::settings::picture`): a photo, kept cropped under the data folder ([`PICTURE`]), or a
//! colour from the twelve ([`COLOUR`]); either shows wherever your disc draws.

use std::cell::RefCell;

/// The signed-in person's key in every roster.
pub const ME: &str = "me";

/// The sample workspace's people in the order they joined: you, then everyone the samples show, by name.
pub const SAMPLE: [&str; 8] = [ME, "Priya Shah", "Alex Kim", "Sam Lee", "Bo Lane", "Kai Ito", "Riley", "Bo Lindqvist"];

thread_local! {
    static ROSTER: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// The workspace's people as the store lists them, you first (the real app); `None` goes back to the sample's.
pub fn set_roster(keys: Option<Vec<String>>) {
    ROSTER.with(|r| *r.borrow_mut() = keys);
}

/// The local UI setting (`ui-settings.json`) that keeps the people this machine has seen in the order it first saw
/// them: a JSON list of keys.
pub const JOINED: &str = "people.joined";

/// The people this machine has seen, in the order it first saw them, with `seen` added: a key seen before keeps its
/// place, a new one goes last, and the list is saved. A person's colour is allocated in this order, so it never changes
/// when someone joins or the peer node lists everyone in another order.
pub fn first_seen(seen: impl IntoIterator<Item = String>) -> Vec<String> {
    use crate::pages::foundations::settings;
    let mut joined: Vec<String> = settings::get(JOINED).and_then(|s| crate::json_from_str::<Vec<String>>(&s).ok()).unwrap_or_default();
    let known = joined.len();
    for k in seen {
        if !joined.contains(&k) {
            joined.push(k);
        }
    }
    if joined.len() > known {
        settings::set(JOINED, &crate::json_to_string(&joined).unwrap_or_else(|_| "[]".into()));
    }
    joined
}

/// A peer chat member's key in the roster: [`ME`] for you, else their machine key (the one their Direct row carries),
/// else their member id.
pub fn member_key(m: &nova_data::peers::Member) -> &str {
    if m.me {
        ME
    } else if m.key.is_empty() {
        &m.id
    } else {
        &m.key
    }
}

/// A person's fill: `key` is their id in the store, a sample person's name, or [`ME`]. Yours is marked yours
/// (`nova_kit::marks::own`), so every disc it reaches draws your face as it is now: the picture you set or the colour you
/// picked.
pub fn fill(key: &str) -> u32 {
    fill_with(key, &[])
}

/// [`fill`] with `joined` in the workspace too, after everyone already in it (a sample that adds people of its own).
pub fn fill_with(key: &str, joined: &[&str]) -> u32 {
    if key == ME {
        if let Some(c) = picked() {
            return nova_kit::marks::own(nova_kit::marks::colour_fill(c));
        }
    }
    let fill = ROSTER.with(|r| {
        let r = r.borrow();
        let mut roster: Vec<&str> = match r.as_ref() {
            Some(keys) => keys.iter().map(String::as_str).collect(),
            None => SAMPLE.to_vec(),
        };
        roster.extend_from_slice(joined);
        nova_kit::marks::person_fill(key, &roster)
    });
    if key == ME {
        nova_kit::marks::own(fill)
    } else {
        fill
    }
}

/// The local UI setting that keeps the colour you picked for your disc: one of the twelve, by its palette index.
pub const COLOUR: &str = "profile.colour";

/// Your picture under the data folder: a square PNG [`PICTURE_PX`] on a side, never anywhere else.
pub const PICTURE: &str = "profile/picture.png";

/// The side of the square your picture is kept at: four times the largest disc it draws in, so it is sharp at 2x.
pub const PICTURE_PX: u32 = 256;

/// What the picker says when the file chosen is not a picture Nova reads.
pub const NOT_A_PICTURE: &str = "Nova reads PNG and JPEG pictures.";

/// Your disc's colour: the one you picked ([`set_colour`]), else the one your key gives you in the workspace.
pub fn my_colour() -> usize {
    picked().unwrap_or_else(|| {
        ROSTER.with(|r| {
            let r = r.borrow();
            let roster: Vec<&str> = match r.as_ref() {
                Some(keys) => keys.iter().map(String::as_str).collect(),
                None => SAMPLE.to_vec(),
            };
            nova_kit::marks::person_colour(ME, &roster)
        })
    })
}

/// The colour you picked, when it is one of the twelve.
fn picked() -> Option<usize> {
    crate::pages::foundations::settings::get(COLOUR)?.parse().ok().filter(|c| nova_kit::marks::OFFERED_COLOURS.contains(c))
}

/// Picks `c` (one of the twelve) for your disc and keeps it in the local settings; every disc marked yours draws it at
/// once (`nova_kit::marks::own`), however long ago its fill was read.
pub fn set_colour(c: usize) {
    if !nova_kit::marks::OFFERED_COLOURS.contains(&c) {
        return;
    }
    crate::pages::foundations::settings::set(COLOUR, &c.to_string());
    nova_kit::marks::own::set_own_colour(Some(nova_kit::marks::colour_fill(c)));
}

/// Where your picture is kept, when the app keeps local data.
pub fn picture_path() -> Option<std::path::PathBuf> {
    crate::pages::foundations::settings::data_dir().map(|d| d.join(PICTURE))
}

/// Takes the photo at `src` as your picture: cropped to a square from its centre, kept under the data folder, and shown
/// at once. A file that is not a PNG or JPEG picture changes nothing and says [`NOT_A_PICTURE`].
pub fn set_picture(src: &std::path::Path) -> Result<(), String> {
    let img = make_picture(src, picture_path().as_deref())?;
    show_picture(&img);
    Ok(())
}

/// The photo at `src` as your picture: its centre square, turned the way the camera was held, at [`PICTURE_PX`]; kept as
/// a PNG at `keep` when given (written beside it, then moved into place). Off the UI thread is fine; nothing shows.
pub fn make_picture(src: &std::path::Path, keep: Option<&std::path::Path>) -> Result<image::RgbaImage, String> {
    use image::ImageDecoder;
    fn not<E>(_: E) -> String {
        NOT_A_PICTURE.to_string()
    }
    let reader = image::ImageReader::open(src).map_err(not)?.with_guessed_format().map_err(not)?;
    if !matches!(reader.format(), Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)) {
        return Err(NOT_A_PICTURE.to_string());
    }
    let mut decoder = reader.into_decoder().map_err(not)?;
    let turn = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut photo = image::DynamicImage::from_decoder(decoder).map_err(not)?;
    photo.apply_orientation(turn);
    let square = photo.resize_to_fill(PICTURE_PX, PICTURE_PX, image::imageops::FilterType::Lanczos3).to_rgba8();
    if let Some(keep) = keep {
        let could_not = |e: std::io::Error| format!("Could not keep the picture: {e}");
        std::fs::create_dir_all(keep.parent().unwrap_or(keep)).map_err(could_not)?;
        let next = keep.with_extension("png.next");
        square.save_with_format(&next, image::ImageFormat::Png).map_err(|e| format!("Could not keep the picture: {e}"))?;
        std::fs::rename(&next, keep).map_err(could_not)?;
    }
    Ok(square)
}

/// Shows `img` (a square from [`make_picture`]) on every disc marked yours.
pub fn show_picture(img: &image::RgbaImage) {
    let mut bgra = img.clone();
    // GPUI's RenderImage is BGRA.
    for p in bgra.pixels_mut() {
        p.0.swap(0, 2);
    }
    let photo = std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(bgra)]));
    nova_kit::marks::set_own_photo(Some(photo.into()));
}

/// Back to your initials: the kept picture is removed.
pub fn clear_picture() {
    if let Some(p) = picture_path() {
        let _ = std::fs::remove_file(p);
    }
    nova_kit::marks::set_own_photo(None);
}

/// Your face as the app starts: the colour you picked and the picture you kept (nothing in scene renders and tests,
/// which keep no local data, so a face a scene staged stays).
pub fn load_profile() {
    if crate::pages::foundations::settings::data_dir().is_none() {
        return;
    }
    nova_kit::marks::own::set_own_colour(picked().map(nova_kit::marks::colour_fill));
    let photo = picture_path().and_then(|p| image::open(p).ok()).map(|img| img.to_rgba8());
    match photo {
        Some(img) => show_picture(&img),
        None => nova_kit::marks::set_own_photo(None),
    }
}

#[cfg(test)]
mod tests {
    fn offered(fill: u32) -> bool {
        nova_kit::marks::is_person_colour(fill)
    }

    /// The sample's people each wear an offered colour of their own, and every person the sample sidebar shows, in a
    /// People row or in a group's face stack, wears an offered one, as does every member Settings lists. The planted
    /// control: a fixed avatar fill is caught.
    #[test]
    fn the_sample_people_wear_offered_colours_one_each() {
        let fills: Vec<u32> = super::SAMPLE.iter().map(|k| super::fill(k)).collect();
        assert!(fills.iter().all(|f| offered(*f)), "every sample person wears an offered colour: {fills:06x?}");
        let mut apart = fills.clone();
        apart.sort_unstable();
        apart.dedup();
        assert_eq!(apart.len(), fills.len(), "one colour each: {fills:06x?}");
        let mut seen = Vec::new();
        for dm in crate::fixtures::sample_sidebar().direct {
            match &dm.who {
                nova_shell::DmWho::Person { fill, .. } => seen.push((dm.name.to_string(), *fill)),
                nova_shell::DmWho::Group(faces) => {
                    for f in faces {
                        if let nova_kit::overlays::Lead::Avatar(i, fill) = f {
                            seen.push((format!("{} in {}", i, dm.name), *fill));
                        }
                    }
                }
                _ => {}
            }
        }
        assert!(seen.len() >= 3, "the sample sidebar shows people: {seen:?}");
        let off: Vec<_> = seen.iter().filter(|(_, f)| !offered(*f)).collect();
        assert!(off.is_empty(), "people in the sidebar in a colour that is not offered: {off:06x?}");
        assert!(!offered(nova_kit::theme::avatar::PRIYA), "control: a fixed avatar fill is caught");
        let members: Vec<(String, u32)> = crate::pages::settings::data::members().into_iter().map(|m| (m.name.to_string(), m.fill)).collect();
        let off: Vec<_> = members.iter().filter(|(_, f)| !offered(*f)).collect();
        assert!(off.is_empty(), "workspace members in a colour that is not offered: {off:06x?}");
    }

    /// The real app's roster keeps the store's people apart, you included, and clearing it goes back to the sample.
    #[test]
    fn a_roster_keeps_the_stores_people_apart() {
        let sample = super::fill("Priya Shah");
        super::set_roster(Some(vec![super::ME.into(), "k1".into(), "k2".into()]));
        let worn = [super::fill(super::ME), super::fill("k1"), super::fill("k2")];
        super::set_roster(None);
        assert!(worn[0] != worn[1] && worn[1] != worn[2] && worn[0] != worn[2], "three people, three colours: {worn:06x?}");
        assert_eq!(super::fill("Priya Shah"), sample, "back to the sample's colours");
    }

    /// The sample's people (you, Priya, Alex and the three after them, the sidebar's People among them) wear six hues no
    /// two of which sit side by side on the twelve-colour wheel, and a new person changes no one's colour.
    #[test]
    fn the_samples_people_never_wear_neighbouring_hues() {
        use nova_kit::marks::{person_colour, OFFERED_COLOURS};
        let n = OFFERED_COLOURS.len();
        let at = |c: usize| OFFERED_COLOURS.iter().position(|&o| o == c).expect("an offered colour");
        let worn: Vec<(&str, usize)> = super::SAMPLE[..6].iter().map(|k| (*k, at(person_colour(k, &super::SAMPLE)))).collect();
        for (i, (a, x)) in worn.iter().enumerate() {
            for (b, y) in &worn[i + 1..] {
                let d = (x + n - y) % n;
                assert!(d != 0 && d != 1 && d != n - 1, "{a} and {b} wear neighbouring hues ({x} and {y} round the wheel)");
            }
        }
        for k in super::SAMPLE {
            assert_eq!(super::fill_with(k, &["Newcomer"]), super::fill(k), "{k} keeps their colour when someone joins");
        }
    }

    /// The real app's roster is the order this machine first saw each person (`people.joined`), kept across launches: a
    /// list the peer node gives in another order moves no one, and a newcomer goes last.
    #[test]
    fn people_keep_the_order_this_machine_first_saw_them() {
        let dir = std::env::temp_dir().join(format!("seq-people-joined-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("SEQUENCE_DATA", &dir);
        crate::pages::foundations::settings::enable_for_this_test();
        let keys = |v: &[&str]| v.iter().map(|k| k.to_string()).collect::<Vec<String>>();
        assert_eq!(super::first_seen(keys(&[super::ME, "b2", "a1"])), keys(&[super::ME, "b2", "a1"]));
        assert_eq!(super::first_seen(keys(&[super::ME, "a1", "c3", "b2"])), keys(&[super::ME, "b2", "a1", "c3"]), "the first order holds; the newcomer goes last");
        let saved = crate::pages::foundations::settings::get_in(&dir, super::JOINED).unwrap_or_default();
        assert_eq!(crate::json_from_str::<Vec<String>>(&saved).unwrap_or_default(), keys(&[super::ME, "b2", "a1", "c3"]), "kept in the settings file");
    }

    /// A data folder of the test's own, with the local settings switched on for this test only.
    fn data_folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("seq-people-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("SEQUENCE_DATA", &dir);
        crate::pages::foundations::settings::enable_for_this_test();
        dir
    }

    /// Clears your photo when the test ends, pass or panic.
    struct Cleared;
    impl Drop for Cleared {
        fn drop(&mut self) {
            nova_kit::marks::set_own_photo(None);
        }
    }

    /// A JPEG photo 200 wide and 300 tall in a folder of its own: green in its centre square, red above and below it,
    /// so a crop that is not the centre square shows red.
    fn tall_photo(dir: &std::path::Path) -> std::path::PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let img = image::RgbImage::from_fn(200, 300, |_, y| if (50..250).contains(&y) { image::Rgb([40, 160, 90]) } else { image::Rgb([220, 40, 40]) });
        let p = dir.join("tall.jpg");
        img.save(&p).unwrap();
        p
    }

    /// Your picture is the photo's centre square at [`super::PICTURE_PX`], kept as a PNG at [`super::PICTURE`] under the
    /// data folder and shown at once on your disc only; the photo and its folder are left as they were.
    #[test]
    fn a_picture_is_the_photos_centre_square_kept_in_the_data_folder() {
        let data = data_folder("picture");
        let _cleared = Cleared;
        let elsewhere = data.with_extension("photos");
        let photo = tall_photo(&elsewhere);
        let before = std::fs::read(&photo).unwrap();
        assert_eq!(super::set_picture(&photo), Ok(()));
        let kept = data.join(super::PICTURE);
        assert_eq!(super::picture_path().as_deref(), Some(kept.as_path()));
        assert_eq!(image::ImageFormat::from_path(&kept).ok(), Some(image::ImageFormat::Png));
        let img = image::open(&kept).expect("kept as a picture").to_rgb8();
        assert_eq!(img.dimensions(), (super::PICTURE_PX, super::PICTURE_PX));
        let green = |p: &image::Rgb<u8>| p.0[1] > 120 && p.0[0] < 90;
        for (x, y) in [(super::PICTURE_PX / 2, 1), (super::PICTURE_PX / 2, super::PICTURE_PX - 2), (1, super::PICTURE_PX / 2)] {
            assert!(green(img.get_pixel(x, y)), "({x}, {y}) is from the centre square: {:?}", img.get_pixel(x, y));
        }
        assert_eq!(std::fs::read(&photo).unwrap(), before, "the photo is left as it was");
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 1, "nothing is written beside it");
        assert!(nova_kit::marks::own_photo().is_some(), "shown at once");
        assert!(nova_kit::marks::is_own(super::fill(super::ME)), "on your disc");
        assert!(super::SAMPLE[1..].iter().all(|k| !nova_kit::marks::is_own(super::fill(k))), "and nobody else's");
        super::clear_picture();
        assert!(!kept.exists() && nova_kit::marks::own_photo().is_none(), "cleared: the copy is gone and your initials are back");
        let _ = std::fs::remove_dir_all(&elsewhere);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A file that is not a picture Nova reads changes nothing: the picture you had stays, kept and shown, and the
    /// picker gets plain words.
    #[test]
    fn a_file_that_is_not_a_picture_keeps_the_picture_you_had() {
        let data = data_folder("not-a-picture");
        let _cleared = Cleared;
        let elsewhere = data.with_extension("photos");
        assert_eq!(super::set_picture(&tall_photo(&elsewhere)), Ok(()));
        let kept = std::fs::read(data.join(super::PICTURE)).unwrap();
        let notes = elsewhere.join("notes.png");
        std::fs::write(&notes, "a shopping list, not a picture").unwrap();
        assert_eq!(super::set_picture(&notes), Err(super::NOT_A_PICTURE.to_string()));
        assert_eq!(super::set_picture(&elsewhere.join("gone.png")), Err(super::NOT_A_PICTURE.to_string()), "a file that is gone too");
        assert_eq!(std::fs::read(data.join(super::PICTURE)).unwrap(), kept, "the picture you had is kept");
        assert!(nova_kit::marks::own_photo().is_some(), "and still shown");
        let _ = std::fs::remove_dir_all(&elsewhere);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A colour you pick is your disc's from then on, kept in the local settings; nobody else's colour moves, and your
    /// initials keep the Pilots' dark ink on it.
    #[test]
    fn a_colour_you_pick_is_yours_and_moves_no_one_else() {
        use nova_kit::marks::{colour_fill, OFFERED_COLOURS};
        let data = data_folder("colour");
        let others: Vec<u32> = super::SAMPLE[1..].iter().map(|k| super::fill(k)).collect();
        let given = super::my_colour();
        assert_eq!(nova_kit::marks::own::colour(super::fill(super::ME)), colour_fill(given), "before a pick: the colour your key gives you");
        for pick in OFFERED_COLOURS.iter().copied().filter(|&c| c != given) {
            super::set_colour(pick);
            assert_eq!(super::my_colour(), pick);
            let mine = super::fill(super::ME);
            assert_eq!(nova_kit::marks::own::colour(mine), colour_fill(pick), "colour {pick} is your disc's");
            assert!(nova_kit::marks::is_own(mine), "still marked yours");
            assert_eq!(nova_kit::marks::initials_ink(mine), nova_kit::marks::palette::SHAPE_EYE, "with dark initials");
            assert_eq!(super::SAMPLE[1..].iter().map(|k| super::fill(k)).collect::<Vec<_>>(), others, "no one else's colour moves");
            assert_eq!(crate::pages::foundations::settings::get_in(&data, super::COLOUR), Some(pick.to_string()), "kept in the local settings");
        }
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A peer chat member is keyed as their Direct row is (their machine key), you as [`super::ME`], and a member the
    /// chat has no key for by their member id.
    #[test]
    fn a_peer_member_is_keyed_as_their_direct_row() {
        let bo = nova_data::peers::Member { id: "m7".into(), key: "ab12".into(), name: "Bo Lane".into(), ..Default::default() };
        assert_eq!(super::member_key(&bo), "ab12");
        let me = nova_data::peers::Member { id: "m1".into(), key: "cd34".into(), me: true, ..Default::default() };
        assert_eq!(super::member_key(&me), super::ME);
        let keyless = nova_data::peers::Member { id: "m9".into(), ..Default::default() };
        assert_eq!(super::member_key(&keyless), "m9");
    }

    /// Where a fixed avatar fill (`theme::avatar::PRIYA`, `JORDAN`, `MAX`) is named in a source file's code, line by
    /// line: under the module's own name or the alias the file imports it as, up to the file's test module (a
    /// `#[cfg(test)] mod name {` block; a `mod name;` line naming a test file cuts nothing).
    fn fixed_fills(src: &str) -> Vec<usize> {
        let tests = src.match_indices("#[cfg(test)]\nmod ").map(|(at, _)| at).find(|&at| src[at..].lines().nth(1).is_some_and(|l| l.trim_end().ends_with('{')));
        let code = tests.map_or(src, |at| &src[..at]);
        let mut modules = vec!["avatar".to_string()];
        modules.extend(code.lines().filter_map(|l| l.trim().strip_prefix("use nova_kit::theme::avatar as ")?.strip_suffix(';').map(str::to_string)));
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let mut out = Vec::new();
        for (n, line) in code.lines().enumerate() {
            for name in modules.iter().flat_map(|m| ["PRIYA", "JORDAN", "MAX"].map(|c| format!("{m}::{c}"))) {
                let mut from = 0;
                while let Some(at) = line[from..].find(&name) {
                    let (start, end) = (from + at, from + at + name.len());
                    if !line[..start].ends_with(word) && !line[end..].starts_with(word) {
                        out.push(n + 1);
                    }
                    from = end;
                }
            }
        }
        out
    }

    /// No person in the scenes' code takes a fixed avatar fill: each asks [`super::fill`] for their own colour (test
    /// modules and test files are left out). The planted controls: the scan finds a fixed fill in a planted line, under
    /// an alias, and past a test file's `mod` line.
    #[test]
    fn no_person_takes_a_fixed_avatar_fill() {
        assert_eq!(fixed_fills("    Lead::Avatar(\"PS\".into(), avatar::PRIYA),\n    avatar::MAXIMUM"), vec![1], "control: the scan finds a planted fixed fill");
        let planted = "#[cfg(test)]\nmod card_tests;\nuse nova_kit::theme::avatar as fills;\nfn f() -> u32 { fills::JORDAN }\n#[cfg(test)]\nmod tests {\n    fn g() -> u32 { avatar::MAX }\n}\n";
        assert_eq!(fixed_fills(planted), vec![4], "control: an alias is caught, a test file's `mod` line cuts nothing, the test module is left out");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![root.clone()];
        let mut bad = Vec::new();
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).expect("read src").flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
                if !name.ends_with(".rs") || name.ends_with("tests.rs") {
                    continue;
                }
                let src = std::fs::read_to_string(&p).expect("read file");
                for line in fixed_fills(&src) {
                    bad.push(format!("{}:{line}", p.strip_prefix(&root).unwrap_or(&p).display()));
                }
            }
        }
        bad.sort();
        assert!(bad.is_empty(), "people on a fixed avatar fill: {bad:#?}");
    }
}
