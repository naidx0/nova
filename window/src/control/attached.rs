//! What came with a letter: by its whole name and how large it is. A press brings it and shows it. A letter can come from
//! anybody, so nothing of it is ever started: Nova shows what can only show itself, and lays all else into the downloads.

use std::path::{Path, PathBuf};

use nova_desk::came::Id;
use nova_desk::words::{file_size, short_path};
use nova_model::DecisionId;
use nova_model::brain::Attached;
use nova_model::files::FileKind;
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
    if shows(&path) {
        links::open_file(nova, thing, &path, true);
    } else if nova.desk.is_here(thing) {
        let own = nova.pretend.then(|| nova.data.join("downloads"));
        let post = nova.post();
        std::thread::spawn(move || {
            let name = |it: &Path| it.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let from = PathBuf::from(path);
            let none = || std::io::Error::other("there is no folder for downloads");
            let laid = own.or_else(nova_pages::fresh::folder).ok_or_else(none).and_then(|to| lays(&from, &to));
            let words = match laid {
                Ok(it) => format!("{} is in {}.", name(&it), it.parent().map(name).unwrap_or_default()),
                Err(why) => format!("{} could not be laid into the downloads: {why}", name(&from)),
            };
            post.send(move |n: &mut Nova| n.tell(words));
        });
    } else {
        nova.tell(format!("It lies on the other computer, in {}", short_path(&path)));
    }
}

/// By its real name, or with a number behind that when another file has it. What lies there already is not laid there twice.
/// The mark that it came from outside goes along.
fn lays(from: &Path, folder: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let part = |it: Option<&std::ffi::OsStr>| it.unwrap_or_default().to_string_lossy().into_owned();
    let (name, end) = (part(from.file_stem()), from.extension().map(|it| format!(".{}", part(Some(it)))));
    let end = end.unwrap_or_default();
    let mut to = folder.join(part(from.file_name()));
    for n in 2.. {
        match std::fs::File::create_new(&to) {
            Ok(_) => break,
            Err(why) if why.kind() == std::io::ErrorKind::AlreadyExists => {
                if to.is_file() && std::fs::read(&to)? == std::fs::read(from)? {
                    return Ok(to);
                }
                to = folder.join(format!("{name} ({n}){end}"));
            }
            Err(why) => return Err(why),
        }
    }
    // What was cut off in the middle does not stay there under that name.
    std::fs::copy(from, &to).inspect_err(|_| _ = std::fs::remove_file(&to))?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::{lays, shows};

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
