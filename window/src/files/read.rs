//! Reading a file that shows, away from the window: a thread for each, that looks twice in a second whether somebody wrote
//! it again. It ends with the pane.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant, SystemTime};

use nova_desk::words;
use nova_model::ThingId;
use nova_model::files::FileKind;
use ruzstd::decoding::StreamingDecoder;
use stencil_highlight::Lines;
use stencil_image::{Format, Limits, PremulBitmap};
use stencil_media::{Backdrop, Svg};
use stencil_mesh::{Files as Beside, Format as Shape, Input, Lookup, MapSource, Mesh};
use stencil_model::{Texture, Textures};
use stencil_ui::color::PremulRgba8;
use stencil_ui::gfx::{ImageData, ImageFormat, Size};

use super::fits::{fills, fits};
use super::{Blender, came};
use crate::lately::Kept;
use crate::nova::Post;
use crate::plugs::{self, Plugged};

const LOOKS: Duration = Duration::from_millis(400);
/// More of a text than this is not read, and a picture is not larger than what a graphics card takes.
const MOST: u64 = 16 << 20;
pub const SIDE: u32 = 8_192;

/// What was in it.
#[derive(Clone)]
pub enum Got {
    Words(Arc<str>),
    Lines(Arc<Text>),
    Table(Arc<Table>),
    Picture(Seen),
    Solid(Arc<Solid>),
    /// The engine of the browser draws it, and has to do so anew.
    Page,
    Plug(Arc<Plugged>),
    Not(String),
}

#[derive(Clone)]
pub struct Seen {
    pub is: Drawn,
    /// How large it is as a file. What is drawn can be a smaller one.
    pub size: Size,
    /// It is dark and lets the ground through: it wants a light one.
    pub on_light: bool,
    /// What stands under it, when it is not all there is to see.
    pub says: Option<&'static str>,
    pub tiny: Tiny,
}

/// What stands in the place of a picture for the moment until it was read again.
#[derive(Clone, Default)]
pub enum Tiny {
    /// It has none: lines are small as they are.
    #[default]
    No,
    Has(Arc<ImageData>),
    /// It has no more dots itself.
    Same,
    /// This is one.
    Is,
}

/// So many dots it has at most, across and down.
const TINY: f32 = 96.0;

#[derive(Clone)]
pub enum Drawn {
    Dots(Arc<ImageData>),
    Lines(Svg),
}

impl Got {
    /// What a picture takes in memory. Words and rows are small beside it.
    pub fn weighs(&self) -> usize {
        match self {
            Got::Picture(it) => it.weighs(),
            Got::Plug(it) => it.size,
            _ => 0,
        }
    }

    /// Also of one that was kept on the disk or made by somebody else.
    pub fn with_tiny(self) -> Self {
        match self {
            Got::Picture(it) if matches!(it.tiny, Tiny::No) => Got::Picture(it.with_tiny()),
            it => it,
        }
    }

    /// It only stands there until the picture was read again.
    pub fn is_tiny(&self) -> bool {
        matches!(self, Got::Picture(Seen { tiny: Tiny::Is, .. }))
    }

    /// All that it takes, the words of a text too. What a table or a model takes nobody counted.
    pub fn bytes(&self) -> usize {
        match self {
            Got::Words(it) => it.len(),
            Got::Lines(it) => it.all.capacity() + it.begins.capacity() * size_of::<usize>(),
            _ => self.weighs(),
        }
    }

    /// To let go of it gives nothing back: somebody else has it too, or it is small.
    pub fn is_held(&self) -> bool {
        match self {
            Got::Picture(Seen { is: Drawn::Dots(it), .. }) => Arc::strong_count(it) > 1,
            Got::Plug(it) => Arc::strong_count(it) > 1,
            _ => true,
        }
    }
}

impl Kept for Seen {
    fn tiny(&self) -> Option<Self> {
        let is = match &self.tiny {
            Tiny::Has(it) => Drawn::Dots(it.clone()),
            Tiny::Same => self.is.clone(),
            Tiny::No | Tiny::Is => return None,
        };
        Some(Self { is, tiny: Tiny::Is, ..self.clone() })
    }
}

impl Kept for Got {
    fn tiny(&self) -> Option<Self> {
        if let Got::Picture(it) = self { it.tiny().map(Got::Picture) } else { None }
    }
}

impl Seen {
    pub fn weighs(&self) -> usize {
        match (&self.is, &self.tiny) {
            (Drawn::Dots(_), Tiny::Is) | (Drawn::Lines(_), _) => 0,
            (Drawn::Dots(it), _) => it.bytes.len(),
        }
    }

    /// What its dots take, also those of a tiny one.
    #[cfg(test)]
    pub fn weighs_here(&self) -> usize {
        if let Drawn::Dots(it) = &self.is { it.bytes.len() } else { 0 }
    }

    /// With no more dots than a place has. It still says how large it is as a file.
    pub fn fitting(mut self, place: [f32; 2]) -> Self {
        if let Drawn::Dots(it) = &self.is
            && let Some(small) = fits(it, place)
        {
            self.is = Drawn::Dots(Arc::new(small));
        }
        self.with_tiny()
    }

    /// With no more dots than a place has that it fills from the top, and without what lies under the foot of it.
    pub fn filling(mut self, place: [f32; 2]) -> Self {
        if let Drawn::Dots(it) = &self.is
            && let Some(small) = fills(it, place)
        {
            self.size = Size::new(small.width as f32, small.height as f32);
            self.is = Drawn::Dots(Arc::new(small));
        }
        self.with_tiny()
    }

    /// It is made where the picture is read, and not on the thread of the window.
    fn with_tiny(mut self) -> Self {
        if let Drawn::Dots(it) = &self.is {
            self.tiny = fits(it, [TINY; 2]).map_or(Tiny::Same, |it| Tiny::Has(Arc::new(it)));
        }
        self
    }

    pub fn dots(bitmap: PremulBitmap) -> Self {
        let on_light = Backdrop::of(&bitmap, |it| it) == Backdrop::Light;
        let (width, height) = (bitmap.width, bitmap.height);
        let is = Drawn::Dots(Arc::new(ImageData {
            width,
            height,
            format: ImageFormat::Rgba8Premul,
            bytes: bitmap.into_bytes(),
        }));
        Self { is, size: Size::new(width as f32, height as f32), on_light, says: None, tiny: Tiny::No }
    }

    /// One dot that nobody sees.
    pub fn nothing() -> Self {
        let bytes = vec![0; 4];
        let is = Drawn::Dots(Arc::new(ImageData { width: 1, height: 1, format: ImageFormat::Rgba8Premul, bytes }));
        Self { is, size: Size::new(1.0, 1.0), on_light: false, says: None, tiny: Tiny::No }
    }

    /// `large`: no side has more dots than this.
    pub fn read(path: &Path, large: u32) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|why| gone(&why))?;
        Self::of(&bytes, &path.extension().and_then(|it| it.to_str()).unwrap_or("").to_lowercase(), large)
    }

    /// `end`: of its name, for what does not say in its first bytes what it is.
    pub fn of(bytes: &[u8], end: &str, large: u32) -> Result<Self, String> {
        let no = "This picture cannot be read.";
        if end == "svg" {
            let svg = Svg::parse(bytes, None).map_err(|_| no)?;
            let on_light = Backdrop::measured(&svg) == Some(Backdrop::Light);
            return Ok(Self { size: svg.size(), is: Drawn::Lines(svg), on_light, says: None, tiny: Tiny::No });
        }
        let format = Format::sniff(bytes).or_else(|| Format::from_extension(end)).ok_or(no)?;
        let most = Limits { side: 32_768, pixels: 200_000_000 };
        let dots = stencil_image::decode(format, bytes, most).map_err(|_| no)?;
        // One that lets nothing through is already as the card wants it. Working it over took 10 of 26 ms for 12 million points.
        let mut dots = if dots.pixels.iter().all(|it| it.0[3] == u8::MAX) {
            PremulBitmap {
                width: dots.width,
                height: dots.height,
                pixels: dots.pixels.into_iter().map(|it| PremulRgba8(it.0)).collect(),
            }
        } else {
            dots.premultiply()
        };
        let size = Size::new(dots.width as f32, dots.height as f32);
        while dots.width.max(dots.height) > large {
            dots = stencil_image::halve(&dots);
        }
        Ok(Self { size, ..Self::dots(dots).with_tiny() })
    }
}

pub struct Solid {
    pub mesh: Mesh,
    pub textures: Textures,
}

/// A text by its lines.
pub struct Text {
    pub all: String,
    begins: Vec<usize>,
}

impl Text {
    pub fn new(all: String) -> Self {
        let begins = std::iter::once(0)
            .chain(all.match_indices('\n').map(|(at, _)| at + 1))
            .filter(|at| *at < all.len())
            .collect();
        Self { all, begins }
    }

    pub fn at(&self, line: usize) -> &str {
        let Some(from) = self.begins.get(line) else { return "" };
        let to = self.begins.get(line + 1).copied().unwrap_or(self.all.len());
        self.all[*from..to].trim_end_matches(['\n', '\r'])
    }
}

impl Lines for Text {
    fn len(&self) -> usize {
        self.begins.len()
    }

    fn line(&self, i: usize, out: &mut String) {
        out.clear();
        out.push_str(self.at(i));
    }
}

/// The first row is its head. All cells lie in one text: a piece of memory for each took ten times as much as the file.
pub struct Table {
    all: Box<str>,
    /// Where each cell ends in it, and which cell each row ends with.
    cells: Box<[u32]>,
    rows: Box<[u32]>,
    /// In letters, and whether only numbers stand there.
    pub columns: Vec<(usize, bool)>,
}

impl Table {
    pub fn new(text: &str) -> Self {
        let first = text.lines().next().unwrap_or("");
        let parts = [',', ';', '\t'].into_iter().max_by_key(|c| (first.matches(*c).count(), *c == ',')).unwrap_or(',');
        let rows = cells(text, parts);
        let count = rows.iter().map(Vec::len).max().unwrap_or(0);
        let number = |cell: &str| {
            cell.trim_matches(['$', '%', '€', ' ', '+', '-'])
                .replace([',', '.', ' '], "")
                .bytes()
                .all(|b| b.is_ascii_digit())
        };
        let columns = (0..count).map(|at| {
            let all = || rows.iter().take(1_000).filter_map(move |row| row.get(at));
            let wide = all().map(|cell| cell.chars().count()).max().unwrap_or(0);
            (wide.clamp(3, 44), all().skip(1).any(|it| !it.is_empty()) && all().skip(1).all(|it| number(it)))
        });
        let columns = columns.collect();
        // Each is as large as it has to be from the start: what grows and is cut off then keeps its place on a Mac.
        let flat = || rows.iter().flatten();
        let mut all = String::with_capacity(flat().map(String::len).sum());
        let (mut of_cells, mut of_rows) = (Vec::with_capacity(flat().count()), Vec::with_capacity(rows.len()));
        for row in &rows {
            for cell in row {
                all += cell;
                of_cells.push(all.len() as u32);
            }
            of_rows.push(of_cells.len() as u32);
        }
        Self { all: all.into(), cells: of_cells.into(), rows: of_rows.into(), columns }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// The cells of a row, and none of one that is not there.
    pub fn row(&self, row: usize) -> Vec<&str> {
        let begins = |ends: &[u32], at: usize| at.checked_sub(1).map_or(0, |it| ends[it]) as usize;
        let Some(end) = self.rows.get(row) else { return vec![] };
        let cells = begins(&self.rows, row)..*end as usize;
        cells.map(|it| &self.all[begins(&self.cells, it)..self.cells[it] as usize]).collect()
    }
}

/// Cells in quotes may hold the sign that parts them, a new line, and a quote written twice.
pub fn cells(text: &str, parts: char) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '"' if quoted && letters.peek() == Some(&'"') => {
                letters.next();
                cell.push('"');
            }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            c if c == parts && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|row| row.iter().any(|cell| !cell.is_empty()));
    rows
}

/// What is read, and for whom.
pub struct Reader {
    pub thing: ThingId,
    pub path: PathBuf,
    pub kind: FileKind,
    /// How the files stood when the window got them last. Then they are not read again.
    pub known: Stamps,
    /// Files beside it that it shows too, as they become known.
    pub also: Arc<Mutex<Vec<PathBuf>>>,
    /// Where Nova keeps what it had to make first.
    pub data: PathBuf,
    pub blender: Blender,
}

type Stamp = Option<(SystemTime, u64)>;
pub type Stamps = HashMap<PathBuf, Stamp>;

/// What is in a file, how it stood then, and when somebody began to read it.
pub struct Reading {
    pub began: Instant,
    pub known: Stamps,
    pub got: Got,
}

fn stamp(path: &Path) -> Stamp {
    let it = std::fs::metadata(path).ok()?;
    Some((it.modified().ok()?, it.len()))
}

impl Reader {
    /// Begins, and goes on for as long as somebody holds `alive`.
    pub fn start(mut self, alive: Weak<()>, post: Post) {
        std::thread::spawn(move || {
            let mut last = Stamps::new();
            while alive.strong_count() > 0 {
                let (began, now) = (Instant::now(), self.stamps());
                let first = self.known.is_empty();
                let other = now.iter().any(|(path, it)| self.known.get(path).is_some_and(|was| was != it));
                // One that is being written is read when it has stood still for a moment.
                if first || other && now == last {
                    if let Some(got) = self.meanwhile().filter(|_| first) {
                        self.gives(&post, began, got);
                    }
                    let got = self.read();
                    self.known = self.stamps();
                    self.known.extend(now.clone());
                    self.gives(&post, began, got);
                } else if !other {
                    self.known.extend(now.clone());
                }
                last = now;
                std::thread::sleep(LOOKS);
            }
        });
    }

    fn gives(&self, post: &Post, began: Instant, got: Got) {
        let (thing, path, kind) = (self.thing, self.path.clone(), self.kind);
        let it = Reading { began, known: self.known.clone(), got };
        post.send(move |n| came(n, thing, &path, kind, it));
    }

    /// Blender needs seconds for its file. Until then one sees what is there already.
    fn meanwhile(&self) -> Option<Got> {
        let waits =
            self.kind == FileKind::Blender && self.blender.find().is_some() && !made(&self.path, &self.data)?.exists();
        waits.then(|| before(&self.path, super::AT_IT).unwrap_or_else(Got::Not))
    }

    fn stamps(&self) -> Stamps {
        let also = self.also.lock().map_or(vec![], |all| all.clone());
        let mut all: Stamps =
            also.into_iter().chain([self.path.clone()]).map(|path| (path.clone(), stamp(&path))).collect();
        // Somebody may install it while they look at what is missing.
        if self.kind == FileKind::Blender {
            all.insert("Blender".into(), self.blender.find().and_then(|it| stamp(&it)));
        }
        all
    }

    fn read(&self) -> Got {
        if self.kind == FileKind::Page {
            self.beside(&super::beside::ENDS);
        }
        let got = match self.kind {
            FileKind::Blender => of_blender(&self.path, self.blender.find().as_deref(), &self.data),
            kind => read(&self.path, kind, MOST, SIDE),
        };
        got.unwrap_or_else(Got::Not)
    }

    /// Whoever writes one of these changes how the page looks.
    fn beside(&self, ends: &[&str]) {
        let all = self.path.parent().and_then(|folder| std::fs::read_dir(folder).ok()).into_iter().flatten().flatten();
        let fits = |path: &PathBuf| path.extension().and_then(|it| it.to_str()).is_some_and(|it| ends.contains(&it));
        if let Ok(mut also) = self.also.lock() {
            *also = all.map(|it| it.path()).filter(fits).take(200).collect();
        }
    }
}

/// A document, when it is read within that time. It is read away from the window, so a slow disk holds up nobody.
pub fn at_once(path: &Path, most: Duration) -> Option<Reading> {
    let (gives, gets) = mpsc::channel();
    let path = path.to_owned();
    std::thread::spawn(move || gives.send(now(&path, FileKind::Markdown)));
    gets.recv_timeout(most).ok().flatten()
}

pub fn now(path: &Path, kind: FileKind) -> Option<Reading> {
    let (began, known) = (Instant::now(), Stamps::from([(path.to_owned(), stamp(path))]));
    read(path, kind, MOST, SIDE).ok().map(|got| Reading { began, known, got })
}

/// Its first lines that say something, when a slow disk does not hold them back.
pub fn begins(path: &Path) -> Vec<String> {
    let (gives, gets) = mpsc::channel();
    let path = path.to_owned();
    std::thread::spawn(move || gives.send(text(&path, 2_048).unwrap_or_default()));
    let text = gets.recv_timeout(Duration::from_millis(20)).unwrap_or_default();
    let line = |it: &str| nova_model::clip(&it.split_whitespace().collect::<Vec<_>>().join(" "), 72);
    text.lines().map(line).filter(|it| it.chars().any(char::is_alphanumeric)).take(3).collect()
}

/// So many bytes of a text, and a picture with no side longer than this.
pub fn read(path: &Path, kind: FileKind, most: u64, side: u32) -> Result<Got, String> {
    Ok(match kind {
        FileKind::Page | FileKind::Video | FileKind::Sound | FileKind::Pdf => {
            std::fs::metadata(path).map(|_| Got::Page).map_err(|why| gone(&why))?
        }
        FileKind::Plug(plug) => Got::Plug(Arc::new(plugs::read(plug, path)?)),
        FileKind::Markdown => Got::Words(text(path, most)?.into()),
        FileKind::Text => Got::Lines(Arc::new(Text::new(text(path, most)?))),
        FileKind::Table => Got::Table(Arc::new(Table::new(&text(path, most)?))),
        FileKind::Picture => Got::Picture(Seen::read(path, side)?),
        FileKind::Blender => Got::Picture(Seen::dots(small_picture(path).ok_or(super::NO_BLENDER)?)),
        FileKind::Solid => solid(path)?,
    })
}

/// What a file names beside itself. It names nothing outside of its folder.
fn beside(folder: &Path, name: &str) -> Option<Vec<u8>> {
    std::fs::read(nova_model::files::inside(folder, name)?).ok()
}

fn solid(path: &Path) -> Result<Got, String> {
    let end = path.extension().and_then(|it| it.to_str()).unwrap_or("");
    let format = Shape::from_name(end).ok_or("Nova cannot open this kind")?;
    let bytes = std::fs::read(path).map_err(|why| gone(&why))?;
    let folder = path.parent().unwrap_or(path);
    let mut files = Beside::default();
    let mut mesh = parse(format, &bytes, &files)?;
    // What lies beside it can name more.
    for _ in 0..4 {
        let new: Vec<_> = mesh.requires.iter().filter(|it| matches!(files.get(it), Lookup::Unknown)).cloned().collect();
        if new.is_empty() {
            break;
        }
        for name in new {
            match beside(folder, &nova_model::files::plain(&name)) {
                Some(bytes) => files.insert(&name, bytes.into()),
                None => files.mark_absent(&name),
            }
        }
        mesh = parse(format, &bytes, &files)?;
    }
    for library in mesh.libraries.clone() {
        if let Some(words) = beside(folder, &library).and_then(|it| String::from_utf8(it).ok()) {
            mesh.apply_library(&words);
        }
    }
    let mut textures = Textures::default();
    for (at, material) in mesh.materials.iter().enumerate() {
        for (slot, map) in material.maps() {
            let found = match &map.source {
                MapSource::Encoded { name, bytes } => Texture::decode(bytes, name, SIDE / 2).ok(),
                MapSource::Files(names) => names.iter().find_map(|name| {
                    let bytes = beside(folder, &nova_model::files::plain(name))?;
                    Texture::decode(&bytes, name, SIDE / 2).ok()
                }),
                MapSource::Pixels(_) => None,
            };
            if let Some(texture) = found {
                textures.insert(at, slot, texture);
            }
        }
    }
    Ok(Got::Solid(Arc::new(Solid { mesh, textures })))
}

/// Blender turns its own file into one that others can read, without its window and without the scripts in that file. What
/// it made is kept until the file is another one.
pub fn of_blender(path: &Path, blender: Option<&Path>, data: &Path) -> Result<Got, String> {
    let made = made(path, data).ok_or("The file is not there any more.")?;
    let Some(blender) = blender else { return before(path, super::NO_BLENDER) };
    // One at a time: it takes much memory, and two at the same file would write over each other.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    if !made.exists() {
        // Only the last state of a file is kept.
        let folder = made.parent().unwrap_or(data);
        let _ = std::fs::remove_dir_all(folder);
        std::fs::create_dir_all(folder).map_err(|why| why.to_string())?;
        let half = made.with_extension("half.glb");
        let script = "import bpy, os; bpy.ops.export_scene.gltf(filepath=os.environ['NOVA_GLB'], export_format='GLB', export_apply=True, export_cameras=True)";
        let mut draws = Command::new(blender);
        // Else a console opens over the window and takes the keys.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut draws, 0x0800_0000);
        draws
            .args(["--background", "--factory-startup", "--disable-autoexec"])
            .arg(path)
            .args(["--python-expr", script])
            .env("NOVA_GLB", &half)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let ran = nova_first::status(&mut draws);
        if !ran.is_ok_and(|it| it.success()) || std::fs::rename(&half, &made).is_err() {
            return Err("Blender could not open this file.".into());
        }
    }
    solid(&made)
}

/// The model that Blender makes of this state of its file: each file has a folder of its own.
pub fn made(path: &Path, data: &Path) -> Option<PathBuf> {
    fn name(it: impl Hash) -> String {
        let mut hash = DefaultHasher::new();
        it.hash(&mut hash);
        format!("{:016x}", hash.finish())
    }
    let state = name(stamp(path)?);
    Some(data.join("previews").join(name(path)).join(state + ".glb"))
}

/// The picture inside its file, and why there is no model.
fn before(path: &Path, why: &'static str) -> Result<Got, String> {
    Ok(Got::Picture(Seen { says: Some(why), ..Seen::dots(small_picture(path).ok_or(why)?) }))
}

fn parse(format: Shape, bytes: &[u8], files: &Beside) -> Result<Mesh, String> {
    stencil_mesh::parse(format, bytes, Input::Complete, files)
        .map_err(|_| "Nothing in this file can be shown in 3D.".into())
}

pub fn gone(why: &std::io::Error) -> String {
    match why.kind() {
        std::io::ErrorKind::NotFound => "The file is not there any more.".into(),
        std::io::ErrorKind::PermissionDenied => "Nova may not read this file.".into(),
        std::io::ErrorKind::FileTooLarge => format!("This file cannot be opened: {why}."),
        _ => format!("The file cannot be read: {why}"),
    }
}

fn text(path: &Path, most: u64) -> Result<String, String> {
    let mut bytes = vec![];
    let file = std::fs::File::open(path).map_err(|why| gone(&why))?;
    file.take(most).read_to_end(&mut bytes).map_err(|why| gone(&why))?;
    if bytes.iter().take(8_000).any(|b| *b == 0) {
        return Err("Nova cannot show this kind".into());
    }
    Ok(String::from_utf8(bytes).unwrap_or_else(|it| String::from_utf8_lossy(it.as_bytes()).into_owned()))
}

/// The small picture that Blender puts into its file, near its beginning and upside down. Blocks follow each other, each with
/// a name and its size; Blender 5 has a longer head and longer blocks, and packs all of it in pieces.
fn small_picture(path: &Path) -> Option<PremulBitmap> {
    let mut all = vec![];
    std::fs::File::open(path).ok()?.take(MOST).read_to_end(&mut all).ok()?;
    if all.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        let packed = std::mem::take(&mut all);
        let mut rest = &packed[..];
        while all.len() < 4 << 20
            && let Ok(piece) = StreamingDecoder::new(&mut rest)
        {
            piece.take(4 << 20).read_to_end(&mut all).ok()?;
        }
    }
    let kind = *all.strip_prefix(b"BLENDER")?.first()?;
    let new = kind.is_ascii_digit();
    let (mut at, head) = if new { (17, 32) } else { (12, if kind == b'_' { 20 } else { 24 }) };
    let number = |at: usize| Some(u32::from_le_bytes(all.get(at..at + 4)?.try_into().ok()?) as usize);
    while !all.get(at..)?.starts_with(b"TEST") {
        at = at.checked_add(head + number(at + if new { 16 } else { 4 })?)?;
    }
    let (wide, high, from) = (number(at + head)?, number(at + head + 4)?, at + head + 8);
    let dots = all.get(from..from.checked_add(wide.checked_mul(high)?.checked_mul(4)?)?)?;
    let pixels = dots.chunks_exact(wide.max(1) * 4).rev().flatten().copied().collect::<Vec<u8>>();
    let pixels = pixels.as_chunks().0.iter().map(|it| PremulRgba8(*it)).collect();
    Some(PremulBitmap { width: wide as u32, height: high as u32, pixels })
}

/// How large it is, a paper by its pages. A picture says that itself, once it is read. Away from the window: of a paper it
/// reads all of the file.
pub fn fact(path: &Path, kind: FileKind) -> Option<String> {
    let bytes = path.metadata().ok().filter(|it| it.is_file() && kind != FileKind::Picture)?.len();
    let long = if kind == FileKind::Pdf && bytes <= MOST { pages(&std::fs::read(path).ok()?) } else { None };
    Some(long.map_or_else(|| words::file_size(bytes), |it| words::many(it, "page", "pages")))
}

/// How many pages a paper has. In some that stands where only a whole reader gets at it: then nothing.
fn pages(text: &[u8]) -> Option<usize> {
    let after = |at: usize, what: &[u8]| text[at..].trim_ascii_start().strip_prefix(what);
    let types = text.windows(5).enumerate().filter(|it| it.1 == b"/Type").map(|it| it.0 + 5);
    let one =
        |at: &usize| after(*at, b"/Page").is_some_and(|rest| !rest.first().is_some_and(u8::is_ascii_alphanumeric));
    Some(types.filter(one).count()).filter(|it| *it > 0)
}

#[cfg(test)]
mod tests {
    use stencil_ui::color::Rgba8;

    use super::*;

    /// Whatever its shape and however small its place, something of it stands there until it was read again.
    #[test]
    fn every_picture_has_a_tiny_one() {
        for (width, height) in [(400, 800), (500, 500), (800, 400), (40, 90), (90, 90), (90, 40)] {
            let it = || {
                let (format, bytes) = (ImageFormat::Rgba8Premul, vec![200; (width * height * 4) as usize]);
                let is = Drawn::Dots(Arc::new(ImageData { width, height, format, bytes }));
                Seen { is, ..Seen::nothing() }
            };
            for place in [[102.0, 64.0], [56.0, 40.0], [1_000.0; 2]] {
                for (how, seen) in [("fits", it().fitting(place)), ("fills", it().filling(place))] {
                    let tiny = seen.tiny();
                    let sides = tiny
                        .as_ref()
                        .and_then(|it| if let Drawn::Dots(it) = &it.is { Some([it.width, it.height]) } else { None });
                    let what = format!("{width} by {height} {how} {place:?}: {sides:?}");
                    assert!(sides.is_some_and(|it| it.iter().all(|side| (1..=TINY as u32).contains(side))), "{what}");
                    assert_eq!((seen.weighs() > 0, tiny.map(|it| it.weighs())), (true, Some(0)), "{what}");
                }
                assert!(!Got::Picture(it().fitting(place)).is_held(), "nobody else has it");
            }
        }
    }

    #[test]
    fn a_table_is_read_as_programs_write_it() {
        let it = Table::new("name;price;note\r\n\"Tea; green\";4,50;\"she said \"\"yes\"\"\"\r\n\r\nMilk;1,20;\n");
        assert_eq!(it.row(1), ["Tea; green", "4,50", "she said \"yes\""]);
        assert_eq!(it.len(), 3, "an empty line is no row");
        assert_eq!((it.row(2), it.row(3)), (vec!["Milk", "1,20", ""], vec![]));
        assert_eq!(it.columns.iter().map(|it| it.1).collect::<Vec<_>>(), [false, true, false]);
    }

    #[test]
    fn a_picture_has_its_colours_whether_or_not_it_lets_the_ground_through() {
        let folder = tempfile::tempdir().unwrap();
        for (is, shows) in [([200, 100, 0, 128], [100, 50, 0, 128]), ([200, 100, 0, 255], [200, 100, 0, 255])] {
            let (path, mut out) = (folder.path().join("it.png"), vec![]);
            stencil_image::encode_png(2, 1, &[Rgba8(is); 2], &mut out).unwrap();
            std::fs::write(&path, out).unwrap();
            let Drawn::Dots(dots) = Seen::read(&path, SIDE).unwrap().is else { panic!() };
            assert_eq!(dots.bytes, [shows; 2].concat());
        }
    }

    #[test]
    fn a_model_reads_only_what_lies_in_its_folder() {
        let room = tempfile::tempdir().unwrap();
        let folder = room.path().join("model");
        std::fs::create_dir(&folder).unwrap();
        for at in [folder.join("a.mtl"), room.path().join("b.mtl")] {
            std::fs::write(at, "newmtl red").unwrap();
        }
        assert!(beside(&folder, "a.mtl").is_some() && beside(&folder, "../b.mtl").is_none());
        assert!(beside(&folder, &room.path().join("b.mtl").to_string_lossy()).is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(room.path().join("b.mtl"), folder.join("c.mtl")).unwrap();
            assert!(beside(&folder, "c.mtl").is_none(), "through a link");
        }
    }

    #[test]
    fn a_slow_disk_is_not_waited_for() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("it.md");
        std::fs::write(&path, "# Tea").unwrap();
        assert!(at_once(&path, Duration::ZERO).is_none());
        let it = at_once(&path, Duration::from_secs(9)).map(|it| it.got);
        assert!(matches!(it, Some(Got::Words(it)) if &*it == "# Tea"));
    }

    #[test]
    fn a_text_has_the_lines_that_one_sees() {
        let it = Text::new("one\r\n\ntwo".into());
        assert_eq!((it.len(), it.at(0), it.at(1), it.at(2), it.at(9)), (3, "one", "", "two", ""));
        assert_eq!(Text::new("one\n".into()).len(), 1);
    }
}
