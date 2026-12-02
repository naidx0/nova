//! A project's tile from what the store keeps (plan section 14, P3): the kit draws it (`nova_kit::project_tile`); this
//! turns a stored look, or a folder known only by its name, into the drawn values. A coding thread with a project wears
//! it where the laptop stood; a chat with no project keeps the laptop.

use nova_data::sequence_core::project_look::{self, ProjectLook, PROJECT_GLYPHS};
use nova_data::sequence_core::store::ProjectRow;
use nova_kit::project_tile::ProjectTile;

/// The tile of a look: its glyph (one the app draws) or letters, on its colour, in the ink that reads on it. A plain look
/// has no fill: its glyph takes the colour's shade that reads on each theme's page (3 to 1 for a glyph, 4.5
/// for letters).
pub fn tile(look: &ProjectLook) -> ProjectTile {
    let glyph = look.glyph.as_deref().and_then(|g| PROJECT_GLYPHS.iter().copied().find(|x| *x == g));
    let hex = look.hex();
    let min = if glyph.is_some() { project_look::PLAIN_GLYPH_MIN } else { project_look::PLAIN_LETTERS_MIN };
    let shade = |page: u32| -> gpui::Hsla { gpui::rgb(project_look::plain_ink(hex, page, min)).into() };
    ProjectTile {
        glyph,
        letters: look.letters.clone().into(),
        fill: gpui::rgb(hex).into(),
        ink: gpui::rgb(project_look::ink_on(hex)).into(),
        plain: look.plain.then(|| (shade(project_look::PLAIN_ON_LIGHT), shade(project_look::PLAIN_ON_DARK))),
    }
}

/// The default tile of a project known only by its name (a sample's project, a folder no one added).
pub fn tile_of_name(name: &str) -> ProjectTile {
    tile(&ProjectLook { glyph: None, letters: project_look::letters(name), color: project_look::default_color(name).into(), plain: false })
}

/// The tile of the project at `path` among `rows` (by its path or id), else the default of the folder's name; `None`
/// when there is no project, so the row keeps its kind's own glyph.
pub fn tile_at(path: Option<&str>, rows: &[ProjectRow]) -> Option<ProjectTile> {
    let p = path.filter(|p| !p.trim().is_empty())?;
    Some(match rows.iter().find(|r| r.path == p || r.id == p) {
        Some(r) => tile(&project_look::look(r)),
        None => tile_of_name(p.replace('\\', "/").trim_end_matches('/').rsplit('/').next().unwrap_or(p)),
    })
}

/// The tile a thread wears wherever it is drawn (its header, its row): its folder's ([`tile_at`]), except the folder
/// every chat starts in while no one added it as a project: that one is no project, so the thread keeps its glyph.
pub fn thread_tile(path: Option<&str>, rows: &[ProjectRow]) -> Option<ProjectTile> {
    let p = path?;
    let usual = nova_data::default_folder_path().map(|d| d.to_string_lossy().into_owned());
    if usual.as_deref() == Some(p.trim_end_matches(['/', '\\'])) && !rows.iter().any(|r| r.path == p || r.id == p) {
        return None;
    }
    tile_at(Some(p), rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(path: &str, name: &str, icon: Option<&str>, color: Option<&str>) -> ProjectRow {
        ProjectRow { id: path.into(), name: name.into(), path: path.into(), created_at: 0, icon: icon.map(Into::into), color: color.map(Into::into), style: None }
    }

    /// Each exit: no project keeps the kind's glyph (None); a picked look draws its glyph on its colour; a project with
    /// nothing picked draws its letters; a folder no one added draws its folder name's letters.
    #[test]
    fn a_thread_wears_its_projects_look_or_none() {
        let rows = vec![row("/p/site", "website", Some("globe"), Some("teal")), row("/p/app", "mobile-app", None, None)];
        assert!(tile_at(None, &rows).is_none() && tile_at(Some("  "), &rows).is_none(), "no project: the laptop stays");
        let picked = tile_at(Some("/p/site"), &rows).expect("a project");
        assert_eq!((picked.glyph, picked.fill), (Some("globe"), gpui::rgb(0x12a594).into()));
        let plain = tile_at(Some("/p/app"), &rows).expect("a project");
        assert_eq!((plain.glyph, plain.letters.as_ref()), (None, "MA"));
        assert_eq!(plain.fill, gpui::rgb(project_look::color_hex(project_look::default_color("mobile-app")).unwrap()).into());
        let loose = tile_at(Some("/work/infra-tools/"), &rows).expect("a folder no one added");
        assert_eq!(loose.letters.as_ref(), "IT", "the folder's own name");
    }

    /// A chat in the folder every chat starts in wore "AW" (Agent Work) in its header while its row kept its glyph: that
    /// folder is no project, so no surface draws its letters and the thread keeps its own glyph. Controls: a folder no
    /// one added still wears its name's tile, and the default folder added as a project wears the look picked for it.
    #[test]
    fn the_folder_every_chat_starts_in_wears_no_tile() {
        let usual = nova_data::default_folder_path().expect("a Documents folder").to_string_lossy().into_owned();
        assert!(thread_tile(Some(&usual), &[]).is_none(), "no AW for {usual}");
        assert!(thread_tile(Some("/work/infra-tools"), &[]).is_some(), "control: another folder");
        let added = vec![row(&usual, "Agent Work", Some("globe"), Some("teal"))];
        assert_eq!(thread_tile(Some(&usual), &added).and_then(|t| t.glyph), Some("globe"), "control: added, its own look");
    }

    /// The ink is the one the palette's contrast check picked, so navy's letters are white and sky's are ink.
    #[test]
    fn the_tile_takes_the_ink_that_reads_on_its_colour() {
        let navy = tile(&ProjectLook { glyph: None, letters: "NV".into(), color: "navy".into(), plain: false });
        let sky = tile(&ProjectLook { glyph: None, letters: "SK".into(), color: "sky".into(), plain: false });
        assert_eq!((navy.ink, sky.ink), (gpui::rgb(0xffffff).into(), gpui::rgb(0x141414).into()));
        assert!(navy.plain.is_none(), "filled by default");
    }

    /// A plain look draws no fill, in the shade of its colour that reads on each theme's page.
    #[test]
    fn a_plain_look_has_a_shade_for_each_theme() {
        let sky = tile(&ProjectLook { glyph: Some("globe".into()), letters: "SK".into(), color: "sky".into(), plain: true });
        let (light, dark) = sky.plain.expect("a plain tile");
        assert_eq!(light, gpui::rgb(project_look::plain_ink(0x7cc4ff, project_look::PLAIN_ON_LIGHT, project_look::PLAIN_GLYPH_MIN)).into());
        assert_eq!(dark, gpui::rgb(0x7cc4ff).into(), "sky already reads on the dark page");
        assert_ne!(light, dark, "and is darkened on the light one");
    }
}
