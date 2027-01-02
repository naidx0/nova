//! What Windows really puts on the screen, read back from there and compared with what should be there, dot by dot.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HMODULE};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::*;

/// Where the window stands, and what its ground is.
const AT: [i32; 2] = [0, 0];
const SIZE: [i32; 2] = [1000, 700];
const GROUND: u8 = 38;

struct World {
    window: HWND,
    gpu: ID3D11Device,
    over: Rc<Over>,
    beats: f64,
}

/// One test after the other has the screen, also where each is a program of its own: a window of another one would lie over it.
/// The system takes it back when the program ends.
fn waits_for_the_screen() {
    use windows::Win32::System::Threading::{CreateMutexW, INFINITE, WaitForSingleObject};
    // SAFETY: a name, and a handle that stays as long as this program.
    unsafe { WaitForSingleObject(CreateMutexW(None, false, w!("nova-has-the-screen")).unwrap(), INFINITE) };
}

/// None in the session of services, which has no screen.
fn bare() -> Option<(HWND, ID3D11Device)> {
    let mut session = 0;
    // SAFETY: a plain window of this thread over all others, a device of the card or of the processor, and numbers.
    unsafe {
        let _ = ProcessIdToSessionId(std::process::id(), &mut session);
        if session == 0 {
            println!("NOT CHECKED: there is no screen here");
            return None;
        }
        waits_for_the_screen();
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = WNDCLASSW {
            lpfnWndProc: Some(plain),
            lpszClassName: w!("nova-plays-test"),
            hbrBackground: CreateSolidBrush(COLORREF(u32::from_le_bytes([GROUND, GROUND, GROUND, 0]))),
            ..Default::default()
        };
        RegisterClassW(&class);
        let how = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let ([x, y], [wide, high]) = (AT, SIZE);
        let window =
            CreateWindowExW(how, class.lpszClassName, w!(""), WS_POPUP, x, y, wide, high, None, None, None, None)
                .unwrap();
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let _ = UpdateWindow(window);
        let gpu = [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP].into_iter().find_map(|kind| {
            let mut gpu = None;
            let how = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            let made = D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                how,
                None,
                D3D11_SDK_VERSION,
                Some(&mut gpu),
                None,
                None,
            );
            made.ok().and(gpu)
        });
        Some((window, gpu.expect("a device")))
    }
}

fn world() -> Option<World> {
    let (window, gpu) = bare()?;
    let over = Over::new(window.0 as isize, &gpu).expect("the system can play them");
    let beats = over.beats;
    let world = World { window, gpu, over, beats };
    world.lives(400);
    Some(world)
}

unsafe extern "system" fn plain(
    window: HWND,
    message: u32,
    w: windows::Win32::Foundation::WPARAM,
    l: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    // SAFETY: Windows calls this with a live window.
    unsafe { DefWindowProcW(window, message, w, l) }
}

impl World {
    fn lives(&self, ms: u64) {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            let mut message = MSG::default();
            // SAFETY: the messages of this thread.
            unsafe {
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The next picture that the system shows, and when it was read, before and after.
    fn screen(&self, at: Room) -> (Vec<[u8; 3]>, [f64; 2]) {
        let (wide, high) = (at.wide(), at.high());
        // SAFETY: the picture is as large as the room it is read into, and all of it is given back.
        unsafe {
            let _ = DwmFlush();
            let from = now(self.beats);
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let picture = CreateCompatibleBitmap(screen, wide, high);
            let old = SelectObject(memory, picture.into());
            let copied = BitBlt(memory, 0, 0, wide, high, Some(screen), AT[0] + at.left, AT[1] + at.top, SRCCOPY);
            let to = now(self.beats);
            let head = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wide,
                biHeight: -high,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut about = BITMAPINFO { bmiHeader: head, ..Default::default() };
            let mut dots = vec![[0u8; 4]; (wide * high) as usize];
            SelectObject(memory, old);
            let to_dots = Some(dots.as_mut_ptr().cast());
            GetDIBits(memory, picture, 0, high as u32, to_dots, &mut about, DIB_RGB_COLORS);
            let _ = DeleteObject(picture.into());
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            assert!(copied.is_ok(), "no picture of the screen");
            (dots.iter().map(|it| [it[2], it[1], it[0]]).collect(), [from, to])
        }
    }

    fn shows(&self, come: &[&Plays]) {
        self.changes(come, vec![]);
    }

    fn takes(&self, go: Vec<Plays>) {
        self.changes(&[], go);
    }

    /// With a picture that is nothing but ground, and is on the screen at once.
    fn changes(&self, come: &[&Plays], go: Vec<Plays>) {
        let (before, behind, seen) = self.over.changes(come, go, vec![], true);
        before.unwrap()(&self.picture(|_, _| [GROUND; 3]));
        behind.unwrap()(true);
        seen.unwrap()();
    }

    /// One of the whole window, as the kit gives it. `dot`: its red, green and blue there.
    fn picture(&self, dot: impl Fn(i32, i32) -> [u8; 3]) -> ID3D11Texture2D {
        use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
        let all = (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y)));
        let dots: Vec<[u8; 4]> = all.map(|(x, y)| dot(x, y)).map(|[r, g, b]| [b, g, r, 255]).collect();
        let about = D3D11_TEXTURE2D_DESC {
            Width: SIZE[0] as u32,
            Height: SIZE[1] as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let wide = 4 * SIZE[0] as u32;
        let with = D3D11_SUBRESOURCE_DATA { pSysMem: dots.as_ptr().cast(), SysMemPitch: wide, SysMemSlicePitch: 0 };
        let mut made = None;
        // SAFETY: as many dots as the numbers say.
        unsafe { self.gpu.CreateTexture2D(&about, Some(&with), Some(&mut made)).unwrap() };
        made.unwrap()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // SAFETY: the window of this test.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

/// Looks so often, a little apart, and finds for each picture the moment that it is of. `is`: what should be there at a
/// moment, in seconds since `began`, for each dot. How far the farthest dot is off, and how far the moments lie from the
/// clock when the picture was read.
fn fits(w: &World, at: Room, began: f64, times: usize, is: impl Fn(f64) -> Vec<[f64; 3]>) -> (f64, Vec<f64>) {
    let (mut worst, mut late) = (0.0_f64, vec![]);
    for n in 0..times {
        w.lives(37 + (n as u64 * 53) % 190);
        let (seen, [_, read]) = w.screen(at);
        let off = |t: f64| {
            let should = is(t);
            let far = seen.iter().zip(&should).flat_map(|(a, b)| (0..3).map(move |k| (f64::from(a[k]) - b[k]).abs()));
            far.fold(0.0, f64::max)
        };
        let nearest = |all: &mut dyn Iterator<Item = f64>| {
            all.map(|ms| (off(read + ms / 1000.0 - began), ms))
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.abs().total_cmp(&b.1.abs())))
                .unwrap()
        };
        // Up to seven pictures before it was read, and one after. In a thousandth of a second an edge goes half a dot.
        let near = nearest(&mut (-120..=20).map(f64::from)).1;
        let best = nearest(&mut (-20..=20).map(|part| near + f64::from(part) / 20.0));
        worst = worst.max(best.0);
        late.push(best.1);
    }
    (worst, late)
}

/// Blue, green and red under one that has its colours through its own alpha already.
fn over(dot: [f64; 4]) -> [f64; 3] {
    [0, 1, 2].map(|k| dot[k] * 255.0 + f64::from(GROUND) * (1.0 - dot[3]))
}

fn dot(still: &Still, x: usize, y: usize) -> [f64; 4] {
    [0, 1, 2, 3].map(|k| f64::from(still.dots[4 * (y * still.wide + x) + k]) / 255.0)
}

/// A picture in which no two dots beside each other are alike, of another brightness for each `n`.
fn some(wide: usize, high: usize, n: usize) -> Still {
    let dot = |i: usize| {
        let part = ((i * 7 + i / wide * 13 + n * 41) % 256) as f64 / 255.0;
        [0.9, 0.7, 0.4, 1.0].map(|it| (it * part * 255.0).round() as u8)
    };
    Still { wide, high, dots: (0..wide * high).flat_map(dot).collect() }
}

fn room(left: i32, top: i32, wide: i32, high: i32) -> Room {
    Room { left, top, right: left + wide, bottom: top + high }
}

#[test]
fn a_film_goes_round_in_its_place_and_nowhere_else() {
    let Some(w) = world() else { return };
    let all: Vec<_> = (0..9).map(|n| some(18, 16, n)).collect();
    let times: Vec<_> = (0..=9).map(|n| f64::from(n) * 0.1).collect();
    let (at, around, began) = (room(30, 40, 18, 16), room(20, 30, 38, 36), now(w.beats) - 1000.03);
    let sign = Plays::new(&w.over).unwrap();
    assert!(sign.turns(&all, &times, at, began, 0.8));
    w.shows(&[&sign]);
    w.lives(200);
    let ground = [f64::from(GROUND); 3];
    let is = |t: f64| {
        let still = &all[(t.rem_euclid(0.9) / 0.1) as usize % 9];
        let dot = |(x, y): (i32, i32)| {
            let inside = (10..28).contains(&x) && (10..26).contains(&y);
            if inside { over(dot(still, x as usize - 10, y as usize - 10).map(|it| it * 0.8)) } else { ground }
        };
        (0..36).flat_map(|y| (0..38).map(move |x| (x, y))).map(dot).collect::<Vec<_>>()
    };
    let (worst, late) = fits(&w, around, began, 14, is);
    println!("FILM {worst} of 255 at most, {late:.0?} ms");
    assert!(worst <= 2.0, "{worst} of 255, {late:?}");
    w.takes(vec![sign]);
    w.lives(100);
    let (seen, _) = w.screen(around);
    assert!(seen.iter().all(|it| *it == [GROUND; 3]), "it was taken away");
}

/// A sign that covers half of what lies under it, at its place for good.
fn half(w: &World, at: Room) -> Plays {
    let it = Plays::new(&w.over).unwrap();
    assert!(it.turns(&[Still { wide: 18, high: 16, dots: HALF.repeat(18 * 16) }], &[0.0, 1.0], at, 0.0, 1.0));
    it
}
const HALF: [u8; 4] = [60, 90, 30, 128];

/// Every dot of this place and of a line around it: `under` lies there, and over it `sign`. Around it is ground.
fn has(w: &World, when: &str, at: Room, under: impl Fn(i32, i32) -> [u8; 3], sign: bool) {
    let (left, top, wide) = (at.left - 1, at.top - 1, at.wide() + 2);
    let (seen, _) = w.screen(room(left, top, wide, at.high() + 2));
    for (n, seen) in seen.iter().enumerate() {
        let (x, y) = (left + n as i32 % wide, top + n as i32 / wide);
        let inside = (at.left..at.right).contains(&x) && (at.top..at.bottom).contains(&y);
        let under = if inside { under(x, y) } else { [GROUND; 3] }.map(f64::from);
        let lit = [0, 1, 2].map(|k| f64::from(HALF[k]) + under[k] * 127.0 / 255.0);
        let should = if inside && sign { lit } else { under };
        let off = (0..3).map(|k| (f64::from(seen[k]) - should[k]).abs()).fold(0.0, f64::max);
        assert!(off <= 2.0, "{when}, at {x} {y}: {seen:?} for {should:?}");
    }
}

/// Another dot at each place, so that a still of a wrong one is another one. So is that of another picture, `n`.
fn dots(n: i32) -> impl Fn(i32, i32) -> [u8; 3] + Copy {
    move |x, y| [(x * 5 % 200) as u8, (y * 7 % 200) as u8, (90 + 40 * n) as u8]
}

/// While a picture is on its way to the screen nobody knows which refresh it will be there with. Its places show until then what
/// it has: under a sign that comes, and where one goes. All other dots wait for the picture.
#[test]
fn until_a_picture_is_there_its_places_show_what_it_has() {
    let Some(w) = world() else { return };
    let [left, right] = [room(30, 40, 18, 16), room(90, 40, 18, 16)];
    let (goes, comes) = (half(&w, left), half(&w, right));
    let ground = |_: i32, _: i32| [GROUND; 3];
    w.shows(&[&goes]);
    w.lives(150);
    has(&w, "before", left, ground, true);
    has(&w, "before", right, ground, false);
    let (before, behind, seen) = w.over.changes(&[&comes], vec![goes], vec![], true);
    before.unwrap()(&w.picture(dots(0)));
    w.lives(150);
    has(&w, "while it is on its way", left, dots(0), false);
    has(&w, "while it is on its way", right, dots(0), true);
    behind.unwrap()(true);
    w.lives(150);
    has(&w, "nobody has seen it yet", left, dots(0), false);
    has(&w, "nobody has seen it yet", right, dots(0), true);
    seen.unwrap()();
    w.lives(150);
    has(&w, "once it is there", left, ground, false);
    has(&w, "once it is there", right, ground, true);
}

/// The list of a sign went on with the picture in which it is ours again, and goes on with the next ones. So the system has the
/// sign where it was until that picture has gone out, and then nothing of it lies anywhere. Nobody waits for that.
#[test]
fn one_that_moves_on_leaves_nothing_there() {
    let Some(w) = world() else { return };
    let at = room(30, 40, 18, 16);
    let ground = |_: i32, _: i32| [GROUND; 3];
    let moves = half(&w, at);
    w.shows(&[&moves]);
    w.lives(150);
    let (before, behind, seen) = w.over.changes(&[], vec![], vec![moves], true);
    assert!(before.is_none() && seen.is_none());
    has(&w, "before the picture", at, ground, true);
    behind.unwrap()(true);
    w.lives(150);
    has(&w, "behind it", at, ground, false);
}

/// What lies there for one picture is gone with the next one, in which everything may be elsewhere, whoever has seen the first.
/// After that nothing is told to the system.
#[test]
fn no_still_outlives_the_next_picture() {
    let Some(w) = world() else { return };
    let at = room(30, 40, 18, 16);
    let ground = |_: i32, _: i32| [GROUND; 3];
    let goes = half(&w, at);
    w.shows(&[&goes]);
    w.lives(150);
    let (before, behind, seen) = w.over.changes(&[], vec![goes], vec![], false);
    before.unwrap()(&w.picture(dots(0)));
    behind.unwrap()(true);
    w.lives(150);
    has(&w, "its own picture", at, dots(0), false);
    let (before, behind, nobody) = w.over.changes(&[], vec![], vec![], false);
    assert!(before.is_none() && nobody.is_none());
    behind.unwrap()(true);
    w.lives(150);
    has(&w, "the next one", at, ground, false);
    assert!(w.over.changes(&[], vec![], vec![], false).1.is_none());
    seen.unwrap()();
    w.lives(150);
    has(&w, "whoever comes late", at, ground, false);
}

/// A window that drew nothing for a moment has two changes for its next picture. Behind that the places of both show what it has,
/// until somebody can see it: what lies there for the first change is none of a picture before.
#[test]
fn two_changes_that_go_out_with_one_picture_both_wait_until_it_is_seen() {
    let Some(w) = world() else { return };
    let [left, right] = [room(30, 40, 18, 16), room(90, 40, 18, 16)];
    let (goes, comes) = (half(&w, left), half(&w, right));
    let ground = |_: i32, _: i32| [GROUND; 3];
    w.shows(&[&goes]);
    w.lives(150);
    let first = w.over.changes(&[], vec![goes], vec![], true);
    let second = w.over.changes(&[&comes], vec![], vec![], true);
    let picture = w.picture(dots(0));
    first.0.unwrap()(&picture);
    second.0.unwrap()(&picture);
    first.1.unwrap()(true);
    second.1.unwrap()(false);
    w.lives(150);
    has(&w, "nobody has seen it yet", left, dots(0), false);
    has(&w, "nobody has seen it yet", right, dots(0), true);
    first.2.unwrap()();
    second.2.unwrap()();
    w.lives(150);
    has(&w, "once it is there", left, ground, false);
    has(&w, "once it is there", right, ground, true);
}

type Changes = (Option<With>, Option<Behind>, Option<Does>);

/// As the kit does it with the changes that wait for a picture of a window: see its `beside`. What is left of them is for once
/// the picture was seen.
fn goes_out(picture: &ID3D11Texture2D, waits: &mut Vec<Changes>) -> Vec<Does> {
    let (mut behind, mut seen) = (vec![], vec![]);
    for it in waits.drain(..) {
        it.0.into_iter().for_each(|does| does(picture));
        behind.extend(it.1);
        seen.extend(it.2);
    }
    behind.into_iter().enumerate().for_each(|(n, does)| does(n == 0));
    seen
}

/// As before, and with the picture of the first change goes out one in which no sign comes or goes. What lay there for that
/// picture is gone with the next one all the same.
#[test]
fn a_still_goes_with_the_next_picture_whatever_else_went_out_with_its_own() {
    let Some(w) = world() else { return };
    let at = room(30, 40, 18, 16);
    let ground = |_: i32, _: i32| [GROUND; 3];
    let goes = half(&w, at);
    w.shows(&[&goes]);
    w.lives(150);
    let nothing = || w.over.changes(&[], vec![], vec![], false);
    let mut waits = vec![w.over.changes(&[], vec![goes], vec![], false), nothing()];
    let seen = goes_out(&w.picture(dots(0)), &mut waits);
    w.lives(150);
    has(&w, "its own picture", at, dots(0), false);
    waits.push(nothing());
    goes_out(&w.picture(ground), &mut waits);
    w.lives(150);
    has(&w, "the next one", at, ground, false);
    seen.into_iter().for_each(|does| does());
    w.lives(150);
    has(&w, "whoever comes late", at, ground, false);
}

/// A sign that goes again, and one that comes again, while the pictures before are still on their way. What the newest of them
/// has is what one sees, and once that one is there nothing of an older one is left, whoever says so first.
#[test]
fn of_two_pictures_on_their_way_the_newer_one_is_seen() {
    let Some(w) = world() else { return };
    let at = room(30, 40, 18, 16);
    let ground = |_: i32, _: i32| [GROUND; 3];
    let (one, two) = (half(&w, at), half(&w, at));
    let (before, _, first) = w.over.changes(&[&one], vec![], vec![], true);
    before.unwrap()(&w.picture(dots(0)));
    w.lives(150);
    has(&w, "it came", at, dots(0), true);
    let (before, _, second) = w.over.changes(&[], vec![one], vec![], true);
    before.unwrap()(&w.picture(dots(1)));
    w.lives(150);
    has(&w, "it went before the first was there", at, dots(1), false);
    let (before, _, third) = w.over.changes(&[&two], vec![], vec![], true);
    before.unwrap()(&w.picture(dots(2)));
    w.lives(150);
    has(&w, "another came before the second was there", at, dots(2), true);
    first.unwrap()();
    w.lives(150);
    has(&w, "the first is there", at, dots(2), true);
    third.unwrap()();
    w.lives(150);
    has(&w, "the third is there, and so was the second", at, ground, true);
    second.unwrap()();
    w.lives(150);
    has(&w, "nobody waits any more", at, ground, true);
}

#[test]
fn a_light_goes_through_its_place_and_rests() {
    let Some(w) = world() else { return };
    let light = Still { wide: 40, high: 2, dots: (0..80).flat_map(|i| [((i % 40) as f64 * 6.0) as u8; 4]).collect() };
    let (at, began) = (room(50, 20, 300, 2), now(w.beats) - 480.5);
    let sign = Plays::new(&w.over).unwrap();
    assert!(sign.passes(&light, at, began, 1.0, 1.6, 1.0));
    w.shows(&[&sign]);
    w.lives(200);
    let is = |t: f64| {
        let far = -40.0 + 340.0 * soft((t.rem_euclid(1.6)).min(1.0)).0;
        let row = (0..300).map(|x| {
            let (low, near) = ((f64::from(x) - far).floor(), (f64::from(x) - far).rem_euclid(1.0));
            let of = |x: f64| if (0.0..40.0).contains(&x) { dot(&light, x as usize, 0) } else { [0.0; 4] };
            let (a, b) = (of(low), of(low + 1.0));
            over([0, 1, 2, 3].map(|k| a[k] * (1.0 - near) + b[k] * near))
        });
        row.collect::<Vec<_>>().repeat(2)
    };
    let (worst, late) = fits(&w, at, began, 14, is);
    println!("PASSES {worst} of 255 at most, {late:.0?} ms");
    // Where it goes fastest a thousandth of a second is half a dot, and one dot to the next is six.
    assert!(worst <= 6.0, "{worst} of 255, {late:?}");
}

#[test]
fn a_light_goes_over_letters_and_is_cut_out_by_them() {
    let Some(w) = world() else { return };
    let covers =
        |x: usize, y: usize| if (x / 5 + y / 4).is_multiple_of(2) { ((x * 37 + y * 11) % 256) as u8 } else { 0 };
    let letters: Vec<_> = (0..20).flat_map(|y| (0..200).flat_map(move |x| [covers(x, y); 4])).collect();
    let letters = Still { wide: 200, high: 20, dots: letters };
    // As wide as two of its lights, with nothing between them.
    let band = |x: usize| (128.0 - 128.0 * (x as f64 / 60.0 * std::f64::consts::TAU).cos()).min(255.0) as u8;
    let lights = (0..360).flat_map(|x| {
        [if x < 60 {
            band(x)
        } else if x >= 300 {
            band(x - 300)
        } else {
            0
        }; 4]
    });
    let lights = Still { wide: 360, high: 1, dots: lights.collect() };
    for calm in [[0.4, 0.5, 0.6, 1.0], [0.0; 4]] {
        let (at, began) = (room(33, 90, 200, 20), now(w.beats) - 700.25);
        let sign = Plays::new(&w.over).unwrap();
        assert!(sign.shines(&letters, calm, &lights, at, [-60.0, 300.0], began, 1.0));
        w.shows(&[&sign]);
        w.lives(200);
        let is = |t: f64| {
            let far = -60.0 + 300.0 * t.rem_euclid(1.0);
            let shown = |x: f64| {
                let (low, near) = ((x - far).floor(), (x - far).rem_euclid(1.0));
                let of = |x: f64| if (0.0..360.0).contains(&x) { dot(&lights, x as usize, 0) } else { [0.0; 4] };
                let (a, b) = (of(low), of(low + 1.0));
                let light = [0, 1, 2, 3].map(|k| a[k] * (1.0 - near) + b[k] * near);
                [0, 1, 2, 3].map(|k| light[k] + calm[k] * calm[3].powi(i32::from(k < 3)) * (1.0 - light[3]))
            };
            let row: Vec<_> = (0..200).map(|x| shown(f64::from(x))).collect();
            let dots = (0..20).flat_map(|y| (0..200).map(move |x| (x, y)));
            dots.map(|(x, y)| over(row[x].map(|it| it * f64::from(covers(x, y)) / 255.0))).collect::<Vec<_>>()
        };
        let (worst, late) = fits(&w, at, began, 14, is);
        println!("SHINES over {calm:?}: {worst} of 255 at most, {late:.0?} ms");
        assert!(worst <= 6.0, "{worst} of 255, {late:?}");
        let (under, _) = w.screen(room(33, 111, 200, 24));
        assert!(under.iter().all(|it| *it == [GROUND; 3]), "what lies below the letters is seen");
        w.takes(vec![sign]);
        w.lives(100);
    }
}

/// What the kit shows in a window: pictures in a tree of the system below that of the signs. Of each Windows hears which parts
/// are new.
struct Below {
    chain: windows::Win32::Graphics::Dxgi::IDXGISwapChain1,
    _tree: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
}

impl Below {
    fn new(w: &World, alpha: windows::Win32::Graphics::Dxgi::Common::DXGI_ALPHA_MODE) -> Self {
        use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
        use windows::Win32::Graphics::Dxgi::*;
        // SAFETY: fresh objects for the window of this test.
        unsafe {
            let card: IDXGIDevice = w.gpu.cast().unwrap();
            let makes: IDXGIFactory2 = card.GetAdapter().unwrap().GetParent().unwrap();
            let about = DXGI_SWAP_CHAIN_DESC1 {
                Width: SIZE[0] as u32,
                Height: SIZE[1] as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT | DXGI_USAGE_SHADER_INPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: alpha,
                ..Default::default()
            };
            let chain = makes.CreateSwapChainForComposition(&w.gpu, &about, None).unwrap();
            let device: IDCompositionDevice = DCompositionCreateDevice(&card).unwrap();
            let target = device.CreateTargetForHwnd(w.window, false).unwrap();
            let visual = device.CreateVisual().unwrap();
            visual.SetContent(&chain).unwrap();
            target.SetRoot(&visual).unwrap();
            device.Commit().unwrap();
            Self { chain, _tree: (device, target, visual) }
        }
    }

    /// One that is nothing but ground, and Windows hears that it is new there. Without any part: everywhere.
    fn goes_out(&self, w: &World, parts: &[Room]) {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::Graphics::Dxgi::*;
        let rect = |it: &Room| RECT { left: it.left, top: it.top, right: it.right, bottom: it.bottom };
        let mut parts: Vec<RECT> = parts.iter().map(rect).collect();
        let news = DXGI_PRESENT_PARAMETERS {
            DirtyRectsCount: parts.len() as u32,
            pDirtyRects: parts.as_mut_ptr(),
            ..Default::default()
        };
        // SAFETY: a picture as large as the buffer, and parts that outlive the call.
        unsafe {
            let to: ID3D11Texture2D = self.chain.GetBuffer(0).unwrap();
            w.gpu.GetImmediateContext().unwrap().CopyResource(&to, &w.picture(|_, _| [GROUND; 3]));
            self.chain.Present1(1, DXGI_PRESENT(0), &raw const news).ok().unwrap();
        }
    }
}

/// A title as it stands in the list, 161 wide and 18 high, with a light of 288 that is over it in 2 of 23 seconds.
fn title(w: &World, at: Room, began: f64) -> (Plays, impl Fn(f64) -> Vec<[f64; 3]>) {
    let (wide, high) = (at.wide() as usize, at.high() as usize);
    let covers = move |x: usize, y: usize| {
        if (x / 5 + y / 4).is_multiple_of(2) { ((x * 37 + y * 11) % 200 + 56) as u8 } else { 0 }
    };
    let letters: Vec<_> = (0..high).flat_map(|y| (0..wide).flat_map(move |x| [covers(x, y); 4])).collect();
    let letters = Still { wide, high, dots: letters };
    let calm = [0.97, 0.97, 0.97, 1.0];
    // Darker at both sides, and lighter in its middle.
    let steps = [(0.0, 247.0), (72.0, 163.0), (116.0, 255.0), (172.0, 255.0), (216.0, 163.0), (288.0, 247.0)];
    let shade = move |x: f64| {
        let at = steps.windows(2).find(|it| x <= it[1].0).unwrap_or(&steps[4..6]);
        at[0].1 + (at[1].1 - at[0].1) * (x - at[0].0) / (at[1].0 - at[0].0)
    };
    let row = (0..288).flat_map(|x| {
        let it = shade(f64::from(x) + 0.5).round() as u8;
        [it, it, it, 255]
    });
    let lights = Still { wide: 288, high: 1, dots: row.collect() };
    let sign = Plays::new(&w.over).unwrap();
    assert!(sign.shines(&letters, calm, &lights, at, [-288.0, 6348.0], began, 23.0));
    let is = move |t: f64| {
        let far = -288.0 + 276.0 * t.rem_euclid(23.0);
        let row: Vec<_> = (0..wide)
            .map(|x| {
                let x = x as f64 - far;
                if (0.0..288.0).contains(&x) { shade(x + 0.5) / 255.0 } else { 0.97 }
            })
            .collect();
        let dots = (0..high).flat_map(|y| (0..wide).map(move |x| (x, y)));
        dots.map(|(x, y)| {
            let cover = f64::from(covers(x, y)) / 255.0;
            over([row[x] * cover, row[x] * cover, row[x] * cover, cover])
        })
        .collect::<Vec<_>>()
    };
    (sign, is)
}

/// Words in which a light goes round and round, as over the box.
fn words(w: &World, at: Room, began: f64) -> (Plays, impl Fn(f64) -> Vec<[f64; 3]>) {
    let (wide, high) = (at.wide() as usize, at.high() as usize);
    let covers = |x: usize, y: usize| if (x / 4 + y / 4).is_multiple_of(2) { 230_u8 } else { 0 };
    let letters = (0..high).flat_map(|y| (0..wide).flat_map(move |x| [covers(x, y); 4]));
    let letters = Still { wide, high, dots: letters.collect() };
    let band = |x: usize| if x < 96 || x >= 720 { 200 - ((x % 96) as i32 - 48).unsigned_abs() as u8 * 4 } else { 0 };
    let lights = Still { wide: 816, high: 1, dots: (0..816).flat_map(|x| [band(x); 4]).collect() };
    let it = Plays::new(&w.over).unwrap();
    assert!(it.shines(&letters, [0.6, 0.6, 0.6, 1.0], &lights, at, [-96.0, 720.0], began, 2.4));
    let is = move |t: f64| {
        let far = -96.0 + 300.0 * t.rem_euclid(2.4);
        let of = |x: f64| if (0.0..816.0).contains(&x) { f64::from(band(x as usize)) / 255.0 } else { 0.0 };
        let row: Vec<_> = (0..wide)
            .map(|x| {
                let x = x as f64 - far;
                let (low, near) = (x.floor(), x.rem_euclid(1.0));
                let light = of(low) * (1.0 - near) + of(low + 1.0) * near;
                light + 0.6 * (1.0 - light)
            })
            .collect();
        let dots = (0..high).flat_map(|y| (0..wide).map(move |x| (x, y)));
        dots.map(|(x, y)| {
            let cover = f64::from(covers(x, y)) / 255.0;
            over([row[x] * cover, row[x] * cover, row[x] * cover, cover])
        })
        .collect::<Vec<_>>()
    };
    (it, is)
}

fn film(w: &World, at: Room, pictures: usize, long: f64) -> Plays {
    let all: Vec<_> = (0..pictures).map(|n| some(at.wide() as usize, at.high() as usize, n)).collect();
    let times: Vec<_> = (0..=pictures).map(|n| n as f64 * long / pictures as f64).collect();
    let it = Plays::new(&w.over).unwrap();
    assert!(it.turns(&all, &times, at, 0.0, 1.0));
    it
}

/// All signs of a window in which agents work, where they stand there, and a picture goes out each second in which the time beside
/// the titles is new. Whoever looks sees each title, and the light goes on over it, whichever came first.
#[test]
fn a_title_stays_whatever_is_new_in_the_picture_under_it() {
    use windows::Win32::Graphics::Dxgi::Common::DXGI_ALPHA_MODE_IGNORE;
    let Some(w) = world() else { return };
    let times = [room(230, 163, 24, 18), room(326, 508, 20, 18)];
    let below = Below::new(&w, DXGI_ALPHA_MODE_IGNORE);
    below.goes_out(&w, &[]);
    let mut wrong = vec![];
    // T: a title, each in the next row. W: the words over the box. The first one comes first.
    // Way 0 with words of many widths, a title that is narrower than the other (t), then the ways 5 and 6.
    let widths = [40, 64, 70, 95, 120, 128, 130, 150, 161, 170, 200].map(|wide| (0, "TW", wide));
    let titles = [(0, "Tt", 58), (0, "tT", 58), (0, "TTt", 58), (0, "tTT", 58)];
    let ways =
        (5..7).flat_map(|how| ["TW", "WT", "TTW", "TWT", "WTT", "TTT", "Tt", "tT"].map(|order| (how, order, 58)));
    for (how, order, wide) in widths.into_iter().chain(titles).chain(ways) {
        HOW.store(how, Relaxed);
        let clock = now(w.beats);
        let still = Still { wide: 120, high: 2, dots: [90; 120 * 2 * 4].to_vec() };
        let line = Plays::new(&w.over).unwrap();
        assert!(line.passes(&still, room(310, 537, 644, 2), clock, 1.0, 4.8, 1.0));
        let others = vec![
            line,
            film(&w, room(299, 508, 18, 18), 7, 1.25),
            film(&w, room(284, 17, 16, 16), 75, 2.5),
            film(&w, room(14, 164, 16, 16), 75, 2.5),
        ];
        w.shows(&others.iter().collect::<Vec<_>>());
        // The light over the titles begins in 1.3 seconds.
        let began = now(w.beats) + 1.3;
        let (mut signs, mut looks): (Vec<Plays>, Vec<(String, Room, f64, Box<dyn Fn(f64) -> Vec<[f64; 3]>>)>) =
            (vec![], vec![]);
        for (n, what) in order.chars().enumerate() {
            if what != 'W' {
                let at = room(36, 163 + 56 * looks.len() as i32, if what == 'T' { 161 } else { 110 }, 18);
                let (sign, is) = title(&w, at, began - 23.0);
                signs.push(sign);
                looks.push((format!("title {n}"), at, began - 23.0, Box::new(is)));
            } else {
                let at = room(368, 508, wide, 18);
                let (sign, is) = words(&w, at, clock);
                signs.push(sign);
                looks.push(("words".into(), at, clock, Box::new(is)));
            }
        }
        // All of them with one picture, as where a window hands them over.
        w.shows(&signs.iter().collect::<Vec<_>>());
        let mut lines = vec![String::new(); looks.len()];
        let (from, mut second) = (now(w.beats), 0);
        while now(w.beats) - from < 4.4 {
            for ((what, at, began, is), line) in looks.iter().zip(&mut lines) {
                let gone = now(w.beats) - from;
                if gone as u32 >= second {
                    second += 1;
                    below.goes_out(&w, &times);
                }
                let (worst, late) = fits(&w, *at, *began, 1, is);
                *line += &format!(" {:.1}:{worst:.0}/{:.0}", gone - 1.3, late[0]);
                if worst > 12.0 {
                    wrong.push(format!("way {how}, {order} {wide}, {what}, {:.1} s: {worst:.0} off", gone - 1.3));
                }
            }
        }
        for ((what, ..), line) in looks.iter().zip(lines) {
            println!("TITLE way {how}, {order} {wide}, {what}:{line}");
        }
        w.takes(signs);
        w.takes(others);
        w.lives(60);
    }
    // Red in any case, for only then one sees the lines above.
    panic!("{} wrong: {wrong:#?}", wrong.len());
}
