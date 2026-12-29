//! Drawing for the small windows of ours that lie at a lent one: shapes and words, sharp at the scale of their screen, and
//! nothing around them. Windows' own drawing does it, without the graphics card, because these are small and rarely
//! drawn anew.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows::core::{HSTRING, Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

/// Red, green and blue as in `0x2563d9`, and how much of it.
#[derive(Clone, Copy)]
pub struct Ink(pub u32, pub f32);

pub struct Paper {
    shapes: ID2D1Factory,
    target: ID2D1DCRenderTarget,
    round: ID2D1StrokeStyle,
    writes: IDWriteFactory5,
    /// Nova's own letters. Without them those of the system.
    letters: Option<(IDWriteFontCollection, IDWriteInMemoryFontFileLoader)>,
}

/// Words that are measured and ready to be drawn.
pub struct Words {
    layout: IDWriteTextLayout,
    pub wide: f32,
    /// How much higher than one line.
    pub more: f32,
}

/// One sheet while it is drawn on, in points from its corner.
pub struct Pen<'a>(&'a Paper);

impl Paper {
    pub fn new(font: Option<&'static [u8]>) -> Result<Self> {
        // SAFETY: makes objects of this thread; the letters live as long as the program.
        unsafe {
            let shapes: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dots =
                D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let target = shapes.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: dots,
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            let round = shapes.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            let writes: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)?;
            // The usual contrast makes light words on a dark ground fat.
            let how = writes.cast::<IDWriteFactory>()?.CreateCustomRenderingParams(
                1.8,
                0.0,
                0.0,
                DWRITE_PIXEL_GEOMETRY_FLAT,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
            )?;
            target.SetTextRenderingParams(&how);
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let letters = font.and_then(|font| letters(&writes, font).ok());
            Ok(Self { shapes, target, round, writes, letters })
        }
    }

    /// One line cut with an ellipsis when `wrap` is false, or as many lines as it takes, none wider than `most`.
    pub fn words(&self, words: &str, size: f32, weight: i32, most: f32, wrap: bool) -> Result<Words> {
        // SAFETY: objects of this thread.
        unsafe {
            let weight = DWRITE_FONT_WEIGHT(weight);
            let (normal, wide) = (DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
            let format = match &self.letters {
                Some((own, _)) => {
                    self.writes.CreateTextFormat(w!("Geist"), own, weight, normal, wide, size, w!("en-us"))?
                }
                None => self.writes.CreateTextFormat(w!("Segoe UI"), None, weight, normal, wide, size, w!("en-us"))?,
            };
            if wrap {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK)?;
            } else {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let sign = self.writes.CreateEllipsisTrimmingSign(&format)?;
                let cut = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                format.SetTrimming(&cut, &sign)?;
            }
            let layout = self.writes.CreateTextLayout(&HSTRING::from(words), &format, most, size * 1.4)?;
            let mut about = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut about)?;
            let more = (about.height * (1.0 - 1.0 / about.lineCount.max(1) as f32)).ceil();
            // It is drawn only inside its room.
            layout.SetMaxHeight(size * 1.4 + more)?;
            Ok(Words { layout, wide: about.widthIncludingTrailingWhitespace.min(most).ceil(), more })
        }
    }

    /// Draws a sheet of so many dots. `scale`: how many of them are a point.
    pub fn draws(&self, size: (i32, i32), scale: f32, draw: impl FnOnce(&Pen) -> Result<()>) -> Result<Sheet> {
        let sheet = Sheet::new(size)?;
        // SAFETY: draws on the sheet, which lives on.
        unsafe {
            self.target.BindDC(sheet.canvas, &RECT { left: 0, top: 0, right: size.0, bottom: size.1 })?;
            self.target.BeginDraw();
            self.target.Clear(None);
            self.target.SetTransform(&Matrix3x2::scale(scale, scale));
            let drawn = draw(&Pen(self));
            self.target.EndDraw(None, None).and(drawn)?;
            Ok(sheet)
        }
    }
}

/// Something that is drawn, to be shown as often as one likes. Drawing takes a millisecond or two, showing a tenth of it.
pub struct Sheet {
    pub canvas: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    dots: *mut u32,
    pub size: (i32, i32),
}

impl Sheet {
    /// With nothing on it.
    pub fn new(size: (i32, i32)) -> Result<Self> {
        let about = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.0,
                // From the top down.
                biHeight: -size.1,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: all of it is given back in `drop`.
        unsafe {
            let mut dots = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &about, DIB_RGB_COLORS, &mut dots, None, 0)?;
            let canvas = CreateCompatibleDC(None);
            let before = SelectObject(canvas, bitmap.into());
            Ok(Self { canvas, bitmap, before, dots: dots.cast(), size })
        }
    }

    /// Row by row: blue, green, red and how much of it are the bytes of one number.
    pub fn dots(&mut self) -> &mut [u32] {
        // SAFETY: the dots live as long as the bitmap, and this has it. Before one looks, Windows has to be done with them.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.dots, (self.size.0 * self.size.1) as usize)
        }
    }

    /// This window looks like it from now on, and is here. `there`: how much of it shows.
    pub fn shows(&self, it: HWND, (x, y): (i32, i32), there: u8) -> Result<()> {
        let (at, size, zero) = (POINT { x, y }, SIZE { cx: self.size.0, cy: self.size.1 }, POINT::default());
        let how = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: there,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let (none, all) = (COLORREF(0), Some(&raw const how));
        // SAFETY: a window of ours and a canvas that lives as long as this.
        unsafe {
            let canvas = Some(self.canvas);
            UpdateLayeredWindow(it, None, Some(&at), Some(&size), canvas, Some(&zero), none, all, ULW_ALPHA)
        }
    }

    /// Red, green, blue and how much of it.
    #[cfg(test)]
    pub fn colors(&mut self) -> Vec<[u8; 4]> {
        let plain = |dot: &mut u32| {
            let [b, g, r, a] = dot.to_le_bytes();
            let full = |c: u8| (u32::from(c) * 255 / u32::from(a.max(1))).min(255) as u8;
            [full(r), full(g), full(b), a]
        };
        self.dots().iter_mut().map(plain).collect()
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: made by `new`, given back once.
        unsafe {
            SelectObject(self.canvas, self.before);
            let _ = DeleteDC(self.canvas);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

impl Drop for Paper {
    fn drop(&mut self) {
        if let Some((_, loader)) = &self.letters {
            // SAFETY: made and named by us.
            let _ = unsafe { self.writes.UnregisterFontFileLoader(loader) };
        }
    }
}

unsafe fn letters(
    writes: &IDWriteFactory5,
    font: &'static [u8],
) -> Result<(IDWriteFontCollection, IDWriteInMemoryFontFileLoader)> {
    // SAFETY: the letters live as long as the program, and the loader is taken back in `drop`.
    unsafe {
        let loader = writes.CreateInMemoryFontFileLoader()?;
        writes.RegisterFontFileLoader(&loader)?;
        let file = loader.CreateInMemoryFontFileReference(writes, font.as_ptr().cast(), font.len() as u32, None)?;
        let all = writes.CreateFontSetBuilder()?;
        all.AddFontFile(&file)?;
        let all = writes.CreateFontCollectionFromFontSet(&all.CreateFontSet()?)?;
        Ok((all.cast()?, loader))
    }
}

impl Pen<'_> {
    fn ink(&self, Ink(color, much): Ink) -> Result<ID2D1SolidColorBrush> {
        let part = |shift: u32| ((color >> shift) & 255) as f32 / 255.0;
        let color = D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a: much };
        // SAFETY: a brush of this thread.
        unsafe { self.0.target.CreateSolidColorBrush(&color, None) }
    }

    /// `[left, top, wide, high]`, with round corners.
    pub fn plate(&self, [x, y, wide, high]: [f32; 4], corner: f32, ink: Ink) -> Result<()> {
        let rect = D2D_RECT_F { left: x, top: y, right: x + wide, bottom: y + high };
        let ink = self.ink(ink)?;
        // SAFETY: draws on our own sheet.
        unsafe {
            self.0.target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: corner, radiusY: corner }, &ink)
        };
        Ok(())
    }

    /// The same as a line, inside of it.
    pub fn edge(&self, [x, y, wide, high]: [f32; 4], corner: f32, line: f32, ink: Ink) -> Result<()> {
        let half = line / 2.0;
        let rect = D2D_RECT_F { left: x + half, top: y + half, right: x + wide - half, bottom: y + high - half };
        let (ink, corner) = (self.ink(ink)?, corner - half);
        let shape = D2D1_ROUNDED_RECT { rect, radiusX: corner, radiusY: corner };
        // SAFETY: as above.
        unsafe { self.0.target.DrawRoundedRectangle(&shape, &ink, line, None) };
        Ok(())
    }

    pub fn disc(&self, (x, y): (f32, f32), radius: f32, ink: Ink) -> Result<()> {
        self.plate([x - radius, y - radius, radius * 2.0, radius * 2.0], radius, ink)
    }

    /// A shape with round corners: `line` makes it larger all around. Without `filled` only that line.
    pub fn shape(&self, corners: &[(f32, f32)], line: f32, ink: Ink) -> Result<()> {
        let at = |(x, y): (f32, f32)| Vector2 { X: x, Y: y };
        let Some((first, rest)) = corners.split_first() else { return Ok(()) };
        let rest: Vec<_> = rest.iter().map(|corner| at(*corner)).collect();
        let ink = self.ink(ink)?;
        // SAFETY: as above.
        unsafe {
            let shape = self.0.shapes.CreatePathGeometry()?;
            let way = shape.Open()?;
            way.BeginFigure(at(*first), D2D1_FIGURE_BEGIN_FILLED);
            way.AddLines(&rest);
            way.EndFigure(D2D1_FIGURE_END_CLOSED);
            way.Close()?;
            self.0.target.FillGeometry(&shape, &ink, None);
            self.0.target.DrawGeometry(&shape, &ink, line, &self.0.round);
        }
        Ok(())
    }

    /// Their upper left corner, on a whole dot.
    pub fn write(&self, words: &Words, (x, y): (f32, f32), ink: Ink) -> Result<()> {
        let ink = self.ink(ink)?;
        // SAFETY: as above.
        unsafe {
            let how = D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP;
            self.0.target.DrawTextLayout(Vector2 { X: x, Y: y }, &words.layout, &ink, how);
        }
        Ok(())
    }
}
