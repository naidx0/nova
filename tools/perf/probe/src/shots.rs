//! The scene renderer, timed by stage, with the factory's speed levers as flags. The defaults are the proposal:
//! one window reused for every scene (the app opens one per scene, and a debug GPUI compiles its 18 HLSL
//! shaders per window), with a blank frame between scenes so no keyed element state carries over, two draws
//! on a scene's first tile and one on the rest, and PNG encoding on worker threads while the next scene draws. `--fresh-window --passes 2 --encoders 0` reproduces
//! native/app/src/shot.rs (a window per scene, two draws and two readbacks per tile, inline encode).
//! `--shard i/n` renders every n-th job from i, for parallel processes.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use gpui::{point, px, size, App, AppContext, Bounds, TextRenderingMode, WindowHandle};
use nova_kit::units::{set_zoom, WINDOW_H, WINDOW_W};
use nova_kit::{motion, Mode, Theme};
use nova_scenes::{registry::variant_id, Nova, Scene, SCENES};
use nova_shell::Chrome;

use crate::{emit, quiet_display, window_options, Args};

struct Job {
    scene: &'static Scene,
    mode: Mode,
    chrome: Chrome,
    out: PathBuf,
}

fn jobs(args: &Args) -> Vec<Job> {
    let dir = PathBuf::from(args.out.clone().unwrap_or_else(|| "shots".into()));
    let _ = std::fs::create_dir_all(&dir);
    let mut v = Vec::new();
    for scene in SCENES {
        if args.scenes != "all" && !args.scenes.split(',').any(|w| w == scene.id) {
            continue;
        }
        for &(mode, chrome) in scene.variants {
            v.push(Job { scene, mode, chrome, out: dir.join(format!("{}.png", variant_id(scene, mode, chrome))) });
        }
    }
    let (i, n) = args.shard;
    v.into_iter().enumerate().filter(|(k, _)| k % n == i).map(|(_, j)| j).collect()
}

struct Blank;

impl gpui::Render for Blank {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        gpui::div()
    }
}

fn nova_for(job: &Job) -> Nova {
    let mut v = Nova::new((job.scene.route)(), job.chrome);
    v.flags = job.scene.flags;
    v
}

#[derive(Default, Clone, Copy)]
struct Stage {
    open: f64,
    draw: f64,
    readback: f64,
    stitch: f64,
    encode: f64,
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

pub fn run(args: &Args, cx: &mut App) {
    let t_all = Instant::now();
    let jobs = jobs(args);
    motion::set_virtual_now(Some(Instant::now() + Duration::from_millis(560)));
    cx.set_text_rendering_mode(TextRenderingMode::Grayscale);

    // Encoders: RGBA canvas in, RGB PNG out. With 0 encoders the encode runs inline, as the app does.
    let (tx, rx) = mpsc::channel::<(image::RgbaImage, PathBuf)>();
    let rx = std::sync::Arc::new(std::sync::Mutex::new(rx));
    let (done_tx, done_rx) = mpsc::channel::<f64>();
    let mut workers = Vec::new();
    for _ in 0..args.encoders {
        let rx = rx.clone();
        let done_tx = done_tx.clone();
        workers.push(std::thread::spawn(move || loop {
            let job = rx.lock().unwrap().recv();
            let Ok((canvas, out)) = job else { break };
            let t = Instant::now();
            let rgb = image::DynamicImage::ImageRgba8(canvas).to_rgb8();
            if let Err(e) = rgb.save(&out) {
                eprintln!("{}: {e}", out.display());
            }
            let _ = done_tx.send(ms(t));
        }));
    }
    drop(done_tx);

    let mut total = Stage::default();
    let mut handle: Option<WindowHandle<Nova>> = None;
    let mut failed = 0;
    for job in &jobs {
        let t_job = Instant::now();
        let mut st = Stage::default();
        let t = Instant::now();
        cx.set_global(Theme::for_mode(job.mode));
        let reuse = !args.fresh_window && handle.is_some();
        let h = if reuse {
            let h = handle.unwrap();
            // A blank frame first: GPUI keeps keyed element state (hover tweens, a segmented control's
            // selection) only for elements drawn in the last frame, so this drops the previous scene's.
            let _ = cx.update_window(h.into(), |_, window, cx| {
                window.replace_root(cx, |_, _| Blank);
                let arena = window.draw(cx);
                arena.clear(cx);
                window.replace_root(cx, |_, _| nova_for(job));
            });
            h
        } else {
            if let Some(old) = handle.take() {
                let _ = old.update(cx, |_, w, _| w.remove_window());
            }
            let display = quiet_display(cx);
            let bounds = Bounds::centered(display, size(px(WINDOW_W), px(WINDOW_H)), cx);
            match cx.open_window(window_options(bounds, display, false), |_, cx| cx.new(|_| nova_for(job))) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("{}: {e:#}", job.out.display());
                    failed += 1;
                    continue;
                }
            }
        };
        handle = Some(h);
        let scale = h.update(cx, |_, w, _| w.scale_factor()).unwrap_or(1.0);
        set_zoom(2.0 / scale);
        let (cw, ch) = ((job.scene.width * 2.0).round() as u32, (job.scene.height * 2.0).round() as u32);
        let _ = h.update(cx, |v, _, _| {
            v.canvas = Some(job.scene.canvas());
            v.offset = point(px(0.), px(0.));
        });
        st.open = ms(t);
        let (tw, th) = ((WINDOW_W * scale).round() as u32, (WINDOW_H * scale).round() as u32);
        let (nx, ny) = (cw.div_ceil(tw), ch.div_ceil(th));
        let mut canvas = image::RgbaImage::new(cw, ch);
        let mut ok = true;
        for ty in 0..ny {
            for tx in 0..nx {
                let _ = h.update(cx, |v, _, _| v.offset = point(px(-(tx as f32) * WINDOW_W), px(-(ty as f32) * WINDOW_H)));
                let passes = if tx == 0 && ty == 0 { args.passes_first } else { args.passes }.max(1);
                let mut img = None;
                for p in 0..passes {
                    // The app reads back on every pass; `--fresh-window --passes 2` keeps that cost, the
                    // default reads back on the last pass only.
                    let readback = p + 1 == passes || args.fresh_window;
                    let r = cx.update_window(h.into(), |_, window, cx| {
                        let t = Instant::now();
                        window.refresh();
                        let arena = window.draw(cx);
                        arena.clear(cx);
                        let d = ms(t);
                        let t = Instant::now();
                        let img = if readback { Some(window.render_to_image()) } else { None };
                        (d, ms(t), img)
                    });
                    match r {
                        Ok((d, r, i)) => {
                            st.draw += d;
                            st.readback += r;
                            if let Some(i) = i {
                                img = Some(i);
                            }
                        }
                        Err(e) => {
                            eprintln!("{}: {e:#}", job.out.display());
                            ok = false;
                        }
                    }
                }
                let Some(Ok(img)) = img else {
                    ok = false;
                    continue;
                };
                let t = Instant::now();
                let (x0, y0) = (tx * tw, ty * th);
                let (w, hh) = ((cw - x0).min(img.width()), (ch - y0).min(img.height()));
                let part = image::imageops::crop_imm(&img, 0, 0, w, hh).to_image();
                image::imageops::replace(&mut canvas, &part, x0 as i64, y0 as i64);
                st.stitch += ms(t);
            }
        }
        set_zoom(1.0);
        if !ok {
            failed += 1;
            continue;
        }
        if args.encoders == 0 {
            let t = Instant::now();
            let rgb = image::DynamicImage::ImageRgba8(canvas).to_rgb8();
            if let Err(e) = rgb.save(&job.out) {
                eprintln!("{}: {e}", job.out.display());
            }
            st.encode = ms(t);
        } else {
            let _ = tx.send((canvas, job.out.clone()));
        }
        emit(format!(
            "shot {} tiles={} total_ms={:.0} open_ms={:.0} draw_ms={:.0} readback_ms={:.0} stitch_ms={:.0} encode_inline_ms={:.0}",
            job.out.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
            nx * ny,
            ms(t_job),
            st.open,
            st.draw,
            st.readback,
            st.stitch,
            st.encode
        ));
        total.open += st.open;
        total.draw += st.draw;
        total.readback += st.readback;
        total.stitch += st.stitch;
        total.encode += st.encode;
    }
    if let Some(h) = handle.take() {
        let _ = h.update(cx, |_, w, _| w.remove_window());
    }
    drop(tx);
    let t_drain = Instant::now();
    for w in workers {
        let _ = w.join();
    }
    let worker_encode: f64 = done_rx.try_iter().sum();
    emit(format!(
        "shots jobs={} failed={failed} wall_ms={:.0} open_ms={:.0} draw_ms={:.0} readback_ms={:.0} stitch_ms={:.0} encode_inline_ms={:.0} encode_worker_ms={worker_encode:.0} drain_ms={:.0} shard={}/{} fresh_window={} passes_first={} passes={} encoders={}",
        jobs.len(),
        ms(t_all),
        total.open,
        total.draw,
        total.readback,
        total.stitch,
        total.encode,
        ms(t_drain),
        args.shard.0,
        args.shard.1,
        args.fresh_window,
        args.passes_first,
        args.passes,
        args.encoders
    ));
    cx.quit();
    if failed > 0 {
        std::process::exit(1);
    }
}
