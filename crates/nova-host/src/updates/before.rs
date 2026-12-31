//! How a program was before its maker's own word changed it. So Nova lets the program do that, and keeps what was there until the
//! new one has answered.

use nova_agents::updates::Package;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

const NOTE: &str = "before.json";
const COPY: &str = "program";

/// How it was before its maker's own word changed it.
#[derive(Serialize, Deserialize)]
struct Before {
    /// Each link on the way to it, and where it led.
    links: Vec<(PathBuf, PathBuf)>,
    file: PathBuf,
    is: Is,
    #[serde(default)]
    package: Vec<PathBuf>,
}

/// By that one sees whether a file is still the same.
type Is = (u64, Option<SystemTime>);

fn is(file: &Path) -> io::Result<Is> {
    let about = fs::metadata(file)?;
    Ok((about.len(), about.modified().ok()))
}

/// The links on the way to this file, the folders among them too.
fn links(way: &Path) -> Vec<(PathBuf, PathBuf)> {
    let (mut all, mut way) = (vec![], way.to_owned());
    // More than the systems themselves follow.
    for _ in 0..64 {
        let parts: Vec<_> = way.ancestors().map(Path::to_owned).collect();
        let Some((link, to)) = parts.into_iter().rev().find_map(|it| Some((it.clone(), fs::read_link(&it).ok()?)))
        else {
            break;
        };
        let rest = way.strip_prefix(&link).map(Path::to_owned).unwrap_or_default();
        let led = link.parent().unwrap_or(&link).join(&to);
        way = if rest.as_os_str().is_empty() { led } else { led.join(rest) };
        all.push((link, to));
    }
    all
}

fn beside(file: &Path, end: &str) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(end);
    file.with_file_name(name)
}

const BACK: &str = ".nova-back";
const BAD: &str = ".nova-bad";

/// Remembers how it is, with a copy of the program itself. On a Mac that copy is no second one on the disk.
pub fn keeps(way: &Path, file: &Path, keep: &Path) -> io::Result<()> {
    let _ = fs::remove_dir_all(keep);
    // One that did not work, and that somebody still ran when it went.
    let _ = fs::remove_file(beside(file, BAD));
    fs::create_dir_all(keep)?;
    fs::copy(file, keep.join(COPY))?;
    // A maker can ask npm to replace the package, including its regular Windows launcher.
    let mut package = vec![];
    if let Some(installed) = Package::of(file) {
        let manifest = installed.folder().join("package.json");
        let launcher = (way.extension().is_some_and(|ext| ext == "cmd") && way != file).then_some(way);
        for path in [Some(manifest.as_path()), launcher].into_iter().flatten() {
            match fs::symlink_metadata(path) {
                Ok(meta) if meta.is_file() => {
                    fs::copy(path, keep.join(package.len().to_string()))?;
                    package.push(path.to_owned());
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
    }
    let before = Before { links: links(way), file: file.into(), is: is(file)?, package };
    // Without this note there is nothing to go back to, so it comes last.
    fs::write(keep.join(NOTE), serde_json::to_vec(&before)?)
}

pub fn has_kept(keep: &Path) -> bool {
    keep.join(NOTE).is_file()
}

/// It is again as `keeps` found it.
pub fn back(keep: &Path) -> io::Result<()> {
    let before: Before = serde_json::from_slice(&fs::read(keep.join(NOTE))?)?;
    if is(&before.file).ok() != Some(before.is) {
        restore(&before.file, &keep.join(COPY))?;
    }
    for (n, path) in before.package.iter().enumerate() {
        restore(path, &keep.join(n.to_string()))?;
    }
    for (link, to) in &before.links {
        if fs::read_link(link).ok().as_ref() != Some(to) {
            leads(link, to)?;
        }
    }
    Ok(())
}

fn restore(file: &Path, copy: &Path) -> io::Result<()> {
    let (new, bad) = (beside(file, BACK), beside(file, BAD));
    fs::create_dir_all(file.parent().unwrap_or(file))?;
    fs::copy(copy, &new)?;
    // Windows lets nobody write over a program that runs, but it can have another name.
    let moved = file.exists() && fs::rename(file, &bad).is_ok();
    if let Err(why) = fs::rename(&new, file) {
        if moved {
            fs::rename(&bad, file)?;
        }
        return Err(why);
    }
    let _ = fs::remove_file(&bad);
    Ok(())
}

#[cfg(unix)]
fn leads(link: &Path, to: &Path) -> io::Result<()> {
    let new = beside(link, BACK);
    let _ = fs::remove_file(&new);
    std::os::unix::fs::symlink(to, &new)?;
    fs::rename(&new, link)
}

/// A folder there leads to another one without the rights that a link needs, but only the shell can make one that does.
#[cfg(windows)]
fn leads(link: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    // It may be said as seen from the folder of the link.
    let led = link.parent().unwrap_or(link).join(to);
    if !led.is_dir() {
        let _ = fs::remove_file(link);
        return std::os::windows::fs::symlink_file(to, link);
    }
    let _ = fs::remove_dir(link);
    let mut command = std::process::Command::new("cmd");
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let [link, led] = [link, &led].map(|it| nova_model::files::bare(it).display().to_string());
    // Within quotes: a name can have a `&` in it, and that ends a command there.
    command.raw_arg(format!("/d /c mklink /J \"{link}\" \"{led}\""));
    let done = nova_first::output(&mut command)?;
    if done.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(String::from_utf8_lossy(&done.stderr).into_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In a folder with a name that a shell reads in its own way.
    #[test]
    fn what_was_there_comes_back_with_every_link_that_led_to_it() {
        let home = tempfile::tempdir().unwrap();
        let at = |below: &str| nova_model::files::real(home.path()).unwrap().join("one&two").join(below);
        for version in ["1", "2"] {
            fs::create_dir_all(at(version)).unwrap();
            fs::write(at(version).join("it"), version).unwrap();
        }
        let leads = |link: &str, to: &str| leads(&at(link), Path::new(to)).unwrap();
        leads("current", "1");
        // Windows gives a file a second name of that kind only to an administrator, and a folder to anybody.
        let way = if cfg!(windows) { "current/it" } else { "it" };
        if cfg!(unix) {
            leads("it", "current/it");
        }
        let says = || fs::read_to_string(at(way)).unwrap();
        keeps(&at(way), &at("1/it"), &at("keep")).unwrap();
        // Its maker's own word led to the new one and threw the one before away.
        leads("current", "2");
        fs::remove_dir_all(at("1")).unwrap();
        assert_eq!(says(), "2");
        back(&at("keep")).unwrap();
        assert_eq!(says(), "1");
        let led = if cfg!(windows) { at("1") } else { "1".into() };
        assert_eq!(fs::read_link(at("current")).unwrap(), led);
        back(&at("keep")).unwrap();
        assert_eq!(says(), "1", "and once more changes nothing");
        assert_eq!(fs::read_dir(at("1")).unwrap().count(), 1, "nothing of the way back is left");
    }
}
