//! Room for web pages under the window's own picture, so that a menu, a sheet or a thing that is carried is drawn over a
//! page like over everything else, with its shadow and while it fades.
//!
//! The kit hangs its picture into a tree of the system (DirectComposition) and has that tree for itself. A window has one
//! such tree below what stands in it, so there is none left for us beside it. Therefore the kit gets one of ours where it
//! asks the system for it: what it hangs there comes to stand above the pages. When that picture gets a new surface, its
//! first commit waits for the surface to be drawn. Where it does not work there are no pages, and the window is as
//! it was.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::mem::{ManuallyDrop, size_of};
use std::ptr::addr_of_mut;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, POINT, S_OK};
use windows::Win32::Graphics::Direct3D11::{D3D11_BOX, ID3D11Device, ID3D11Texture2D};
use windows::Win32::Graphics::DirectComposition::{
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, DCompositionCreateDevice, IDCompositionDevice,
    IDCompositionSurface, IDCompositionTarget, IDCompositionTarget_Impl, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::Memory::{PAGE_PROTECTION_FLAGS, PAGE_READWRITE, VirtualProtect};
use windows::core::{BOOL, HRESULT, Interface, Ref, Result, implement};

use nova_desk::Ground;

use crate::start::page_ground;

type Make = unsafe extern "system" fn(*mut c_void, HWND, BOOL, *mut *mut c_void) -> HRESULT;

type Commit = unsafe extern "system" fn(*mut c_void) -> HRESULT;

/// No window is larger.
const WIDEST: f32 = 32_768.0;

/// What the system does when it is asked.
static REAL: OnceLock<Make> = OnceLock::new();
static SHOWS: OnceLock<Commit> = OnceLock::new();

thread_local! {
    /// The window that opens now wants no room.
    static PLAIN: Cell<bool> = const { Cell::new(false) };
    /// The room in each window of this thread. One goes only when another takes its place, or when its window closes while
    /// others stay. When the program ends, the system stops the threads of the graphics card's driver first, and to let go
    /// of a page's room then is a crash.
    static ROOMS: RefCell<ManuallyDrop<Vec<Lies>>> = const { RefCell::new(ManuallyDrop::new(vec![])) };
}

struct Lies {
    window: isize,
    room: Room,
    wall: Wall,
    card: ID3D11Device,
    /// It lets through what lies under its picture.
    through: bool,
    /// It has another surface for its pictures, and so many have to go there first. What the kit hangs up is shown at once,
    /// and that would be the bare wall.
    held: u8,
}

fn in_window<T>(window: isize, does: impl FnOnce(&mut Lies) -> T) -> Option<T> {
    ROOMS.with_borrow_mut(|all| all.iter_mut().find(|it| it.window == window).map(does))
}

#[derive(Clone)]
pub struct Room {
    pub device: IDCompositionDevice,
    pages: IDCompositionVisual,
}

impl Room {
    pub fn of(window: isize) -> Option<Self> {
        in_window(window, |it| it.room.clone())
    }

    /// A place for one page in it.
    pub fn place(&self) -> Result<IDCompositionVisual> {
        // SAFETY: objects of this thread; the new one lies above those that are there, and no two pages overlap.
        unsafe {
            let place = self.device.CreateVisual()?;
            self.pages.AddVisual(&place, true, None)?;
            Ok(place)
        }
    }

    pub fn leave(&self, place: &IDCompositionVisual) {
        // SAFETY: as above.
        let _ = unsafe { self.pages.RemoveVisual(place) };
    }
}

/// Whether this window lets through what lies under its picture. When that changes, nothing that is hung up or moved shows
/// until two pictures went out: then all of it at once. The kit hands one over on another thread and says so before it is
/// there, but begins no second one until then.
pub fn lets_through(window: isize, through: bool) {
    in_window(window, |it| {
        if std::mem::replace(&mut it.through, through) != through {
            it.held = 2;
        }
    });
}

pub fn held(window: isize) -> bool {
    in_window(window, |it| it.held > 0).unwrap_or(false)
}

/// One went out.
pub fn shows(window: isize) {
    let last = in_window(window, |it| {
        let last = it.held == 1;
        it.held = it.held.saturating_sub(1);
        last.then(|| it.room.clone())
    });
    if let Some(room) = last.flatten() {
        // SAFETY: the device of this thread.
        let _ = unsafe { room.device.Commit() };
    }
}

/// What draws this window. The signs that lie over its picture are made with it.
pub fn card(window: isize) -> Option<ID3D11Device> {
    in_window(window, |it| it.card.clone())
}

/// This window closes, and others stay.
pub fn leaves(window: isize) {
    let gone = ROOMS.with_borrow_mut(|all| all.extract_if(.., |it| it.window == window).collect::<Vec<_>>());
    drop(gone);
}

/// Stands where the system's own call stood.
unsafe extern "system" fn commit(this: *mut c_void) -> HRESULT {
    if ROOMS.with_borrow(|all| all.iter().any(|it| it.held > 0 && it.room.device.as_raw() == this)) {
        return S_OK;
    }
    // SAFETY: all other devices and windows pass through unchanged.
    unsafe { SHOWS.get().map_or(HRESULT(-1), |real| real(this)) }
}

/// Whether a window of this program gets a tree of ours.
pub fn listens() -> bool {
    REAL.get().is_some()
}

pub fn plain<T>(opens: impl FnOnce() -> T) -> T {
    PLAIN.set(true);
    let it = opens();
    PLAIN.set(false);
    it
}

/// Before the window opens: the next tree it asks for is one of ours.
pub fn listen() -> Result<()> {
    if listens() {
        return Ok(());
    }
    // SAFETY: all devices of the system share one table of what they can do, which stays as long as the program.
    unsafe {
        let device: IDCompositionDevice = DCompositionCreateDevice(None::<&IDXGIDevice>)?;
        let table = std::ptr::from_ref(device.vtable()).cast_mut();
        swap(addr_of_mut!((*table).Commit), commit, &SHOWS)?;
        swap(addr_of_mut!((*table).CreateTargetForHwnd), make, &REAL)
    }
}

/// Another one stands in this line of the table from now on, and what stood there is kept.
///
/// # Safety
/// `line` belongs to a table of the system that stays, and nothing calls it at this moment.
pub unsafe fn swap<T: Copy>(line: *mut T, new: T, had: &OnceLock<T>) -> Result<()> {
    // SAFETY: see above. The page it stands on is writable only for that moment.
    unsafe {
        let mut before = PAGE_PROTECTION_FLAGS::default();
        VirtualProtect(line.cast(), size_of::<T>(), PAGE_READWRITE, &mut before)?;
        let _ = had.set(line.read());
        line.write(new);
        VirtualProtect(line.cast(), size_of::<T>(), before, &mut before)?;
    }
    Ok(())
}

/// Stands where the system's own call stood.
unsafe extern "system" fn make(this: *mut c_void, window: HWND, topmost: BOOL, out: *mut *mut c_void) -> HRESULT {
    let Some(real) = REAL.get() else { return HRESULT(-1) };
    // SAFETY: what we were called with goes on to the system as it came. `out` holds what it made, or nothing.
    unsafe {
        let said = real(this, window, topmost, out);
        if said.is_ok()
            && !topmost.as_bool()
            && !PLAIN.get()
            && let Some(device) = IDCompositionDevice::from_raw_borrowed(&this)
            && let Some(target) = IDCompositionTarget::from_raw_borrowed(&*out)
            && let Ok(tree) = Tree::under(device, target, window.0 as isize)
        {
            // The one we borrowed is let go of, and lives on in the tree.
            drop(IDCompositionTarget::from_raw(std::mem::replace(&mut *out, tree.into_raw())));
        }
        said
    }
}

/// The tree that the kit gets: what it hangs there stands above the pages.
#[implement(IDCompositionTarget)]
struct Tree {
    _target: IDCompositionTarget,
    all: IDCompositionVisual,
    pages: IDCompositionVisual,
    picture: RefCell<Option<IDCompositionVisual>>,
}

impl Tree {
    fn under(device: &IDCompositionDevice, target: &IDCompositionTarget, window: isize) -> Result<IDCompositionTarget> {
        // SAFETY: fresh objects of this device.
        unsafe {
            let (all, pages) = (device.CreateVisual()?, device.CreateVisual()?);
            // The kit made its device ready for this call, so nothing else draws on it now.
            let (wall, card) = wall(device)?;
            all.AddVisual(&wall.is, true, None)?;
            all.AddVisual(&pages, true, &wall.is)?;
            target.SetRoot(&all)?;
            let through = in_window(window, |it| it.through).unwrap_or(false);
            leaves(window);
            let room = Room { device: device.clone(), pages: pages.clone() };
            ROOMS.with_borrow_mut(|all| all.push(Lies { window, room, wall, card, through, held: 0 }));
            Ok(Self { _target: target.clone(), all, pages, picture: RefCell::default() }.into())
        }
    }
}

impl IDCompositionTarget_Impl for Tree_Impl {
    fn SetRoot(&self, visual: Ref<IDCompositionVisual>) -> Result<()> {
        // SAFETY: the kit's own visual, of the device this tree is of.
        unsafe {
            if let Some(before) = self.picture.take() {
                self.all.RemoveVisual(&before)?;
            }
            if let Some(visual) = visual.as_ref() {
                self.all.AddVisual(visual, true, &self.pages)?;
                *self.picture.borrow_mut() = Some(visual.clone());
            }
            Ok(())
        }
    }
}

/// Behind everything lies one colour, so that nobody ever sees through the window: not before its first picture, and not
/// where a page has not grown as fast as its pane.
struct Wall {
    is: IDCompositionVisual,
    /// One dot for the page of each look, made at once: later the kit may draw on the graphics card at any time.
    dots: Vec<(u8, IDCompositionSurface)>,
}

impl Wall {
    fn shows(&self, grey: u8) -> Result<()> {
        // SAFETY: objects of this thread.
        self.dots.iter().find(|it| it.0 == grey).map_or(Ok(()), |(_, dot)| unsafe { self.is.SetContent(dot) })
    }
}

/// The window has another look, and so has what lies behind its pages.
pub fn has_ground(window: isize) {
    let device = in_window(window, |it| it.wall.shows(nova_pages::ground()).map(|()| it.room.device.clone()));
    if let Some(Ok(device)) = device {
        // SAFETY: the device of this thread. While something is held it goes out with that.
        let _ = unsafe { device.Commit() };
    }
}

unsafe fn wall(device: &IDCompositionDevice) -> Result<(Wall, ID3D11Device)> {
    // SAFETY: fresh objects of this device, drawn on while nobody else does.
    unsafe {
        let is = device.CreateVisual()?;
        let (mut dots, mut card) = (vec![], None);
        for grey in Ground::ALL.map(page_ground) {
            if dots.iter().all(|it: &(u8, _)| it.0 != grey) {
                let (dot, of) = dot(device, grey)?;
                dots.push((grey, dot));
                card = Some(of);
            }
        }
        is.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR)?;
        let large = device.CreateScaleTransform()?;
        large.SetScaleX2(WIDEST)?;
        large.SetScaleY2(WIDEST)?;
        is.SetTransform(&large)?;
        let wall = Wall { is, dots };
        wall.shows(nova_pages::ground())?;
        Ok((wall, card.ok_or(windows::Win32::Foundation::E_FAIL)?))
    }
}

/// Also the graphics card that it was drawn with.
unsafe fn dot(device: &IDCompositionDevice, grey: u8) -> Result<(IDCompositionSurface, ID3D11Device)> {
    // SAFETY: as for the wall that it is for.
    unsafe {
        let dot = device.CreateSurface(1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE)?;
        let mut at = POINT::default();
        let drawn: ID3D11Texture2D = dot.BeginDraw(None, &mut at)?;
        let gpu = drawn.GetDevice()?;
        let room = D3D11_BOX {
            left: at.x as u32,
            top: at.y as u32,
            front: 0,
            right: at.x as u32 + 1,
            bottom: at.y as u32 + 1,
            back: 1,
        };
        let colour = [grey, grey, grey, 255];
        gpu.GetImmediateContext()?.UpdateSubresource(&drawn, 0, Some(&room), colour.as_ptr().cast(), 4, 0);
        dot.EndDraw()?;
        Ok((dot, gpu))
    }
}
