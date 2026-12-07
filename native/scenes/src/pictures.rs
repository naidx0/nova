//! Decoding a picture the app shows (attachments, screenshots, the browser's frames, the Files pane): PNG and JPEG
//! with the `image` crate everywhere, GIF and WebP with it on Windows and with macOS ImageIO on macOS, where the app
//! carries no GIF or WebP decoder of its own (native/vendor/README.md, gpui-pre `system_image.rs`).

/// The picture in `bytes`, its first frame when it moves; `None` when it is not a picture the app reads.
pub fn decode(bytes: &[u8]) -> Option<image::DynamicImage> {
    #[cfg(target_os = "macos")]
    if matches!(image::guess_format(bytes), Ok(image::ImageFormat::Gif | image::ImageFormat::WebP)) {
        let first = gpui::decode_with_system(bytes)?.into_iter().next()?;
        return Some(image::DynamicImage::ImageRgba8(first.into_buffer()));
    }
    image::load_from_memory(bytes).ok()
}

/// [`decode`] of a file's bytes.
pub fn open(path: &std::path::Path) -> Option<image::DynamicImage> {
    decode(&std::fs::read(path).ok()?)
}
