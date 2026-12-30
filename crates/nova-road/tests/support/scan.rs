//! Read the drawing through an independent QR reader. Keep the result in memory.

pub fn read(rows: &[Vec<bool>]) -> Option<String> {
    let n = rows.len();
    if n == 0 || rows.iter().any(|row| row.len() != n) {
        return None;
    }
    let width = n * 4;
    let mut pixels = vec![0; width * width];
    for (y, line) in pixels.chunks_exact_mut(width).enumerate() {
        for (x, pixel) in line.iter_mut().enumerate() {
            *pixel = if rows[y / 4][x / 4] { 0 } else { 255 };
        }
    }
    let mut reader = quircs::Quirc::new();
    let mut found = reader.identify(width, width, &pixels);
    let one = found.next()?.ok()?.decode().ok()?;
    if found.next().is_some() {
        return None;
    }
    String::from_utf8(one.payload).ok()
}
