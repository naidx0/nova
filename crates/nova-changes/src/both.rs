//! What one sees of a file, before and now: both are laid where a window on this computer can show them.

use std::fs;
use std::path::{Path, PathBuf};

use nova_model::files::{FileKind, file_url};

use crate::patch::{File, Side};
use crate::see::Shown;
use crate::{Book, Result};

/// So much is kept. The oldest go.
const MOST: u64 = 50 << 20;

/// A place for these bytes. The same ones have it already.
fn lay(folder: &Path, id: &str, path: &str, bytes: impl FnOnce() -> Option<Vec<u8>>) -> Option<PathBuf> {
    let end = Path::new(path).extension()?.to_str()?;
    let place = folder.join(format!("{id}.{end}"));
    if !place.exists() {
        fs::write(&place, bytes()?).ok()?;
    }
    Some(place)
}

fn tidy(folder: &Path) {
    let about = |it: fs::DirEntry| it.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), it.path())));
    let mut all: Vec<_> = fs::read_dir(folder).into_iter().flatten().flatten().filter_map(about).collect();
    all.sort_unstable();
    let mut size: u64 = all.iter().map(|it| it.1).sum();
    for (_, len, path) in all {
        if size <= MOST {
            break;
        }
        size -= len;
        let _ = fs::remove_file(path);
    }
}

/// A page finds what lies beside it where it always was, and what changed too as it was with it: `others`, from its folder.
fn page(html: &str, folder: &Path, others: &[(String, PathBuf)]) -> String {
    let mut html = html.to_owned();
    for (name, place) in others {
        let link = file_url(&place.to_string_lossy());
        for (quote, dot) in [('"', ""), ('"', "./"), ('\'', ""), ('\'', "./")] {
            html = html.replace(&format!("{quote}{dot}{name}{quote}"), &format!("{quote}{link}{quote}"));
        }
    }
    let small = html.to_ascii_lowercase();
    let head = ["<head>", "<head ", "<html", "<!doctype"].iter().find_map(|it| small.find(it));
    let at = head.and_then(|from| small[from..].find('>').map(|end| from + end + 1)).unwrap_or(0);
    html.insert_str(at, &format!("<base href=\"{}/\">", file_url(&folder.to_string_lossy())));
    html
}

impl Book {
    /// Where these files lie as they were and as they are now. Nothing for one that is not on both sides.
    pub fn both(&self, look: &str, files: &[u32], folder: &Path) -> Result<Vec<Option<[String; 2]>>> {
        let shown = self.known(look)?;
        let _ = fs::create_dir_all(folder);
        tidy(folder);
        let one = |at: &u32| {
            let Some(Some(at)) = shown.from.get(*at as usize) else { return None };
            let file = &shown.patch.files[*at];
            let sides = [file.old.as_ref()?, file.new.as_ref()?];
            let place = |side: usize| {
                self.side(&shown, file, sides[side], side, folder).map(|it| it.to_string_lossy().into_owned())
            };
            Some([place(0)?, place(1)?])
        };
        Ok(files.iter().map(one).collect())
    }

    fn side(&self, shown: &Shown, file: &File, it: &Side, side: usize, into: &Path) -> Option<PathBuf> {
        let bytes = |id: &str, path: &str| self.inner().repo.as_file(id, path).ok();
        if FileKind::of(&file.path) != FileKind::Page {
            return lay(into, &it.id, &file.path, || bytes(&it.id, &file.path));
        }
        let place = self.inner().repo.place(&file.path);
        let home = file.path.rsplit_once('/').map_or(String::new(), |(folder, _)| format!("{folder}/"));
        let beside = shown.patch.files.iter().filter(|it| it.path != file.path);
        let others = beside.filter_map(|other| {
            let name = other.path.strip_prefix(&home)?;
            let that = if side == 0 { &other.old } else { &other.new }.as_ref()?;
            Some((name.to_owned(), lay(into, &that.id, &other.path, || bytes(&that.id, &other.path))?))
        });
        let others: Vec<_> = others.collect();
        // Another change may have the same page beside other files.
        let id = format!("{}-{}", &it.id[..12], &shown.look.id[..12]);
        lay(into, &id, &file.path, || {
            Some(page(&String::from_utf8_lossy(&bytes(&it.id, &file.path)?), place.parent()?, &others).into_bytes())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_page_has_its_old_looks_and_all_else_from_where_it_is() {
        let others = [("css/a.css".to_owned(), PathBuf::from("/p/1.css"))];
        let said = page(
            "<!doctype html><html><head><link href='./css/a.css'><img src=\"b.png\">",
            Path::new("/shop"),
            &others,
        );
        let old = file_url("/p/1.css");
        assert_eq!(
            said,
            format!(
                "<!doctype html><html><head><base href=\"{}/\"><link href='{old}'><img src=\"b.png\">",
                file_url("/shop")
            )
        );
        assert!(page("<p>Hi", Path::new("/shop"), &[]).starts_with("<base "));
    }
}
