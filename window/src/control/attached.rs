//! What came with a letter: by its whole name and how large it is. A press brings it and shows it. A letter can come from
//! anybody, so nothing of it is ever started: Nova shows what can only show itself, and lays all else into the downloads.

use std::path::{Path, PathBuf};

use nova_desk::came::Id;
use nova_desk::words::{file_size, short_path};
use nova_model::DecisionId;
use nova_model::brain::Attached;
use nova_model::files::FileKind;
use stencil_image::Limits;
use stencil_ui::{Document, NodeId, ui};

use super::Mine;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;
use crate::talk::{given, links};

/// Kinds of plain text in which nothing can be started.
const PLAIN: [&str; 4] = ["txt", "log", "ics", "vcf"];

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, letter: Id) -> NodeId {
    let files = nova.desk.attached(letter.on, letter.n);
    ui!(retain doc, at => <div class="came-with">
        for it in files.iter(), key = it.part.clone() {
            <button class="act came-file" data-does="attached" aria-label={format!("{} {}, {}", if shows(&it.name) { "Open" } else { "Download" }, it.name, file_size(it.bytes))} aria-busy={nova.desk.is_wanted(letter.on, letter.n, &it.part).to_string()} on:click={{
                let it: Attached = it.clone();
                press(move |n| n.act(|d| d.wants_attached(letter, it.clone())))
            }}><i:{given::icon(&it.name)}/><span class="came-name">{&it.name}</span><span class="came-size">{if nova.desk.is_wanted(letter.on, letter.n, &it.part) { "On its way".into() } else { file_size(it.bytes) }}</span></button>
        }
    </div>)
}

/// It can do nothing but show itself.
fn shows(name: &str) -> bool {
    let end = Path::new(name).extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match FileKind::of(name) {
        FileKind::Picture => end != "svg",
        FileKind::Pdf | FileKind::Table | FileKind::Sound | FileKind::Video => true,
        FileKind::Text => PLAIN.contains(&&*end),
        _ => false,
    }
}

pub fn has(nova: &Nova, card: DecisionId) -> bool {
    nova.desk.letter_asked(card).is_some_and(|it| !nova.desk.attached(it.on, it.n).is_empty())
}

/// A letter that asks something is read as a question. What came with it stands there, too.
pub fn of_card(doc: &mut Document, at: NodeId, nova: &Nova, card: DecisionId) -> NodeId {
    let letter = nova.desk.letter_asked(card);
    ui!(retain doc, at => <div>if let Some(letter) = letter { {|doc: &mut Document, at| draw(doc, at, nova, letter)} }</div>)
}

/// Before each picture: one that was pressed is here, and the question that is read may have files.
pub fn turn(nova: &mut Nova) {
    let card = nova.see::<Mine>().0.borrow().card_read();
    if nova.desk.card_read() != card {
        nova.act(|d| d.reads_card(card));
    }
    if !nova.desk.has_attached_here() {
        return;
    }
    let Some((thing, path)) = nova.act(|d| d.takes_attached()) else { return };
    let here = nova.desk.is_here(thing);
    let picture = FileKind::of(&path) == FileKind::Picture;
    if shows(&path) && !(here && picture) {
        links::open_file(nova, thing, &path, true);
    } else if here {
        let own = nova.pretend.then(|| nova.data.join("downloads"));
        let post = nova.post();
        std::thread::spawn(move || {
            let shown = shows(&path);
            if shown && !std::fs::read(&path).is_ok_and(|it| is_large(&it)) {
                return post.send(move |n: &mut Nova| links::open_file(n, thing, &path, true));
            }
            let name = |it: &Path| it.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let from = PathBuf::from(path);
            let none = || std::io::Error::other("there is no folder for downloads");
            let laid = own.or_else(nova_pages::fresh::folder).ok_or_else(none).and_then(|to| lays(&from, &to));
            let words = match laid {
                Ok(it) => format!("{} is in {}.", name(&it), it.parent().map(name).unwrap_or_default()),
                Err(why) => format!("{} could not be laid into the downloads: {why}", name(&from)),
            };
            let why = if shown { "This picture is too large to show here. " } else { "" };
            post.send(move |n: &mut Nova| n.tell(format!("{why}{words}")));
        });
    } else {
        nova.tell(format!("It lies on the other computer, in {}", short_path(&path)));
    }
}

/// A small file can hold a picture that takes all of the memory. The largest one of a phone is under this.
fn is_large(picture: &[u8]) -> bool {
    let size = Limits::NONE.probe(picture);
    size.is_some_and(|[wide, high]| u64::from(wide) * u64::from(high) > 50_000_000)
}

/// The shell of Windows does something of its own with these when it only shows their folder.
const ACTS: [&str; 4] = ["lnk", "url", "scf", "local"];

/// By its real name, or with a number behind that when another file has it. What lies there already is not laid there twice.
/// The mark that it came from outside goes along, and it gets its name when all of it is there.
fn lays(from: &Path, folder: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let part = |it: Option<&std::ffi::OsStr>| it.unwrap_or_default().to_string_lossy().into_owned();
    let (name, end) = (part(from.file_stem()), from.extension().map(|it| format!(".{}", part(Some(it)))));
    let mut end = end.unwrap_or_default();
    if ACTS.iter().any(|it| end.to_lowercase().strip_prefix('.') == Some(it)) {
        end += ".download";
    }
    let half = folder.join(format!(".nova-{}.download", uuid::Uuid::new_v4()));
    let laid = std::fs::copy(from, &half).and_then(|long| {
        let mut to = folder.join(format!("{name}{end}"));
        for n in 2.. {
            if !to.try_exists()? {
                match gets_name(&half, &to) {
                    Err(why) if why.kind() == std::io::ErrorKind::AlreadyExists => {}
                    done => return done.map(|()| to),
                }
            }
            let there = std::fs::metadata(&to)?;
            if there.is_file() && there.len() == long && std::fs::read(&to)? == std::fs::read(&half)? {
                break;
            }
            to = folder.join(format!("{name} ({n}){end}"));
        }
        Ok(to)
    });
    // It has its name by now, or it is not wanted.
    _ = std::fs::remove_file(&half);
    laid
}

/// Never over another file. A disk that knows no second name for one, as that of a stick, gets it moved.
fn gets_name(half: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::hard_link(half, to) {
        Err(why) if why.kind() != std::io::ErrorKind::AlreadyExists => std::fs::rename(half, to),
        done => done,
    }
}

#[cfg(test)]
mod tests {
    use super::{is_large, lays, shows};

    #[test]
    fn a_picture_with_too_many_points_is_known_by_its_first_bytes() {
        let of = |wide: u32, high: u32| {
            let head = [&b"BM"[..], &[0; 8], &54_u32.to_le_bytes(), &40_u32.to_le_bytes()].concat();
            let bits = [&wide.to_le_bytes()[..], &high.to_le_bytes(), &[1, 0, 24, 0], &[0; 24]].concat();
            is_large(&[head, bits].concat())
        };
        assert!(of(14_000, 14_000) && of(10_000, 5_001));
        assert!(!of(8_064, 6_048) && !is_large(b"no picture"));
    }

    #[test]
    fn only_what_can_do_nothing_but_show_itself_opens() {
        for name in ["a.pdf", "a.PNG", "a.txt", "a.csv", "a.mp4"] {
            assert!(shows(name), "{name}");
        }
        for name in [
            "a.html",
            "a.svg",
            "a.exe",
            "offer.pdf.exe",
            "a.txt.command",
            "a.sh",
            "a.docm",
            "a.zip",
            "a.blend",
            "a.md",
            "a",
            "pdf",
        ] {
            assert!(!shows(name), "{name}");
        }
    }

    #[test]
    fn what_the_shell_of_windows_acts_upon_lies_there_under_a_name_that_it_leaves_alone() {
        let folder = tempfile::tempdir().unwrap();
        let to = folder.path().join("downloads");
        for (name, lies) in [
            ("offer.lnk", "offer.lnk.download"),
            ("Offer.URL", "Offer.URL.download"),
            ("offer.scf", "offer.scf.download"),
            ("nova.exe.local", "nova.exe.local.download"),
            ("offer.pdf.exe", "offer.pdf.exe"),
            ("offer", "offer"),
        ] {
            let from = folder.path().join(name);
            std::fs::write(&from, name).unwrap();
            // Twice is once.
            for _ in 0..2 {
                assert_eq!(lays(&from, &to).unwrap(), to.join(lies));
            }
        }
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 6, "nothing half lies there");
    }

    /// Whoever looks into that folder meanwhile, a person or a program, finds half a file under a name that looks whole,
    /// and on Windows and a Mac one without its mark.
    #[test]
    fn a_file_has_its_name_in_the_downloads_when_all_of_it_is_there_and_not_before() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("offer.zip"), folder.path().join("downloads"));
        std::fs::create_dir(&to).unwrap();
        std::fs::write(&from, vec![7; 200 << 20]).unwrap();
        let (its, looks) = (to.join("offer.zip"), std::sync::atomic::AtomicBool::new(true));
        let less = std::thread::scope(|all| {
            let looks = &looks;
            let sees = all.spawn(move || {
                let mut less = None;
                while looks.load(std::sync::atomic::Ordering::Relaxed) {
                    less = less.or(std::fs::metadata(&its).ok().map(|it| it.len()).filter(|it| *it < 200 << 20));
                }
                less
            });
            lays(&from, &to).unwrap();
            looks.store(false, std::sync::atomic::Ordering::Relaxed);
            sees.join().unwrap()
        });
        assert_eq!(less, None, "it was seen there with so many bytes");
    }
}
