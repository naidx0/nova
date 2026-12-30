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
const AT: [i32; 2] = [60, 70];
const SIZE: [i32; 2] = [420, 240];
const GROUND: u8 = 38;

struct World {
    window: HWND,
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
    let world = World { window, over, beats };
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
        self.over.changes(come, vec![]).into_iter().flatten().for_each(|does| does());
    }

    fn takes(&self, go: Vec<Plays>) {
        self.over.changes(&[], go).into_iter().flatten().for_each(|does| does());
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
        // Up to seven pictures before it was read, and one after.
        let best = (-120..=20)
            .map(|ms| f64::from(ms) / 1000.0)
            .map(|ms| (off(read + ms - began), ms))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(b.1.abs().total_cmp(&a.1.abs())))
            .unwrap();
        worst = worst.max(best.0);
        late.push(best.1 * 1000.0);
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

/// To find out what this system can do: each step says how it went, and what each way of cutting shows.
#[test]
fn probe_what_this_system_takes() {
    use windows::Win32::Graphics::Direct2D::Common::*;
    macro_rules! step {
        ($it:expr) => {
            match $it {
                Ok(it) => {
                    println!("PROBE ok   {}", stringify!($it).chars().take(110).collect::<String>().replace('\n', " "));
                    Some(it)
                }
                Err(no) => {
                    println!(
                        "PROBE FAIL {no:?} {}",
                        stringify!($it).chars().take(160).collect::<String>().replace('\n', " ")
                    );
                    None
                }
            }
        };
    }
    let Some((window, gpu)) = bare() else { return };
    // SAFETY: only to find out, on a window of this test.
    unsafe {
        let mut beats = 0;
        step!(QueryPerformanceFrequency(&mut beats));
        let dxgi = gpu.cast::<IDXGIDevice>().unwrap();
        println!(
            "PROBE card {:?}",
            dxgi.GetAdapter().and_then(|it| it.GetDesc()).map(|it| String::from_utf16_lossy(&it.Description))
        );
        let desk: IDCompositionDesktopDevice = step!(DCompositionCreateDevice3(&dxgi)).unwrap();
        let device: IDCompositionDevice3 = step!(desk.cast()).unwrap();
        let target = step!(desk.CreateTargetForHwnd(window, true)).unwrap();
        let (all, first) = (step!(device.CreateVisual()).unwrap(), step!(device.CreateVisual()).unwrap());
        step!(all.AddVisual(&first, true, None));
        step!(target.SetRoot(&all));
        step!(device.Commit());
        let beats = beats as f64;
        let over =
            Rc::new(Over { device: device.clone(), _target: target, all, first, known: RefCell::default(), beats });
        let world = World { window, over: over.clone(), beats };
        world.lives(300);
        let letters = Still {
            wide: 100,
            high: 10,
            dots: (0..1000).flat_map(|i| [if i % 100 < 50 { 255 } else { 0 }; 4]).collect(),
        };
        step!(over.film(std::slice::from_ref(&letters)));
        step!(over.surface(1, 1, &[60, 120, 200, 255]));
        let goes = step!(device.CreateAnimation()).unwrap();
        step!(goes.SetAbsoluteBeginTime((now(beats) * beats) as i64));
        step!(goes.AddCubic(0.0, 1.0, 2.0, 0.0, 0.0));
        step!(goes.AddRepeat(1.0, 1.0));
        let moved = step!(device.CreateVisual()).unwrap();
        step!(moved.SetOffsetX(&goes));
        step!(moved.SetOffsetX2(1.0));
        step!(moved.SetClip2(&D2D_RECT_F { left: 0.0, top: 0.0, right: 5.0, bottom: 5.0 }));
        let one = Matrix3x2 { M11: 3.0, M12: 0.0, M21: 0.0, M22: 3.0, M31: 0.0, M32: 0.0 };
        step!(moved.SetTransform2(&one));
        step!(moved.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR));
        step!(moved.SetOpacityMode(DCOMPOSITION_OPACITY_MODE_LAYER));
        let up = step!(device.CreateAffineTransform2DEffect()).unwrap();
        step!(up.SetInterpolationMode(D2D1_2DAFFINETRANSFORM_INTERPOLATION_MODE_NEAREST_NEIGHBOR));
        step!(up.SetInterpolationMode(D2D1_2DAFFINETRANSFORM_INTERPOLATION_MODE_LINEAR));
        step!(up.SetBorderMode(D2D1_BORDER_MODE_HARD));
        step!(up.SetBorderMode(D2D1_BORDER_MODE_SOFT));
        step!(up.SetSharpness2(0.0));
        step!(up.SetTransformMatrix(&one));
        step!(up.SetInput(0, None, 0));
        let within = step!(device.CreateCompositeEffect()).unwrap();
        for mode in [D2D1_COMPOSITE_MODE_SOURCE_IN, D2D1_COMPOSITE_MODE_DESTINATION_IN, D2D1_COMPOSITE_MODE_SOURCE_OVER]
        {
            println!("PROBE mode {mode:?} {:?}", within.SetMode(mode));
        }
        step!(within.SetInput(0, None, 0));
        step!(within.SetInput(1, None, 0));
        step!(within.SetInput(0, &up, 0));
        step!(within.SetInput(1, &up, 0));
        let times = step!(device.CreateArithmeticCompositeEffect()).unwrap();
        step!(times.SetCoefficient12(1.0));
        step!(times.SetInput(0, None, 0));
        step!(times.SetInput(1, &up, 0));
        let blend = step!(device.CreateBlendEffect()).unwrap();
        step!(blend.SetMode(D2D1_BLEND_MODE_MULTIPLY));
        step!(device.Commit());

        // The letters are there in the left half only. Below them lies a ground, and what comes out should be that ground
        // in the left half, and nothing else anywhere.
        for (n, name) in ["in, nulls said", "in, nulls not said", "times", "blend", "in, plain transform", "only up"]
            .iter()
            .enumerate()
        {
            let made = || -> Result<IDCompositionVisual2> {
                let both = over.visual(None, [40.0, 40.0])?;
                let shown = over.visual(Some(&over.film(std::slice::from_ref(&letters))?), [0.0; 2])?;
                let ground = over.visual(Some(&over.surface(1, 1, &[60, 120, 200, 255])?), [0.0, 12.0])?;
                let large = Matrix3x2 { M11: 100.0, M12: 0.0, M21: 0.0, M22: 10.0, M31: 0.0, M32: 0.0 };
                ground.SetTransform2(&large)?;
                ground.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR)?;
                both.AddVisual(&shown, true, None)?;
                both.AddVisual(&ground, true, &shown)?;
                let up = device.CreateAffineTransform2DEffect()?;
                up.SetTransformMatrix(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: -12.0 })?;
                if n != 4 {
                    let _ = up.SetInterpolationMode(D2D1_2DAFFINETRANSFORM_INTERPOLATION_MODE_NEAREST_NEIGHBOR);
                    let _ = up.SetBorderMode(D2D1_BORDER_MODE_HARD);
                }
                let effect: IDCompositionEffect = match n {
                    2 => {
                        let it = device.CreateArithmeticCompositeEffect()?;
                        it.SetCoefficient12(1.0)?;
                        it.SetCoefficient22(0.0)?;
                        it.SetCoefficient32(0.0)?;
                        it.SetCoefficient42(0.0)?;
                        it.SetInput(1, &up, 0)?;
                        it.cast()?
                    }
                    3 => {
                        let it = device.CreateBlendEffect()?;
                        it.SetMode(D2D1_BLEND_MODE_MULTIPLY)?;
                        it.SetInput(1, &up, 0)?;
                        it.cast()?
                    }
                    5 => up.cast()?,
                    _ => {
                        let it = device.CreateCompositeEffect()?;
                        it.SetMode(D2D1_COMPOSITE_MODE_SOURCE_IN)?;
                        if n == 0 {
                            let _ = up.SetInput(0, None, 0);
                            let _ = it.SetInput(0, None, 0);
                        }
                        it.SetInput(1, &up, 0)?;
                        it.cast()?
                    }
                };
                both.SetEffect(&effect)?;
                over.all.AddVisual(&both, true, &over.first)?;
                device.Commit()?;
                Ok(both)
            };
            let made = made();
            world.lives(300);
            let (seen, _) = world.screen(room(35, 35, 110, 40));
            let at = |x: usize, y: usize| seen[(y + 5) * 110 + x + 5];
            println!(
                "PROBE way {name}: {:?}, letters {:?}, none {:?}, below {:?}, above {:?}",
                made.as_ref().err(),
                at(10, 5),
                at(80, 5),
                at(10, 17),
                at(10, 0)
            );
            if let Ok(it) = made {
                println!("PROBE off {:?} {:?}", over.all.RemoveVisual(&it), device.Commit());
            }
        }
        println!("PROBE lost {:?}", gpu.GetDeviceRemovedReason());
    }
    panic!("only to read");
}
