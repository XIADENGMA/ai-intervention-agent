//! What the two sides that handle images share: the limits of a task and the format check.
//!
//! `web::uploads::prompt_images` checks the images that arrive over HTTP. `mcp::local_images`
//! reads the images that a prompt names on the disk. Both apply the same limits and name a format
//! from the same first bytes. The items live here, so that neither side imports the other.
//! `web::uploads::prompt_images` re-exports them under their old names.

/// `MAX_IMAGES`: the entries of `prompt_images` that are looked at. Later ones are dropped.
pub const MAX_IMAGES: usize = 8;

/// `MAX_IMAGE_BYTES`: the bytes of one image.
pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

/// `MAX_TOTAL_BYTES`: the bytes of all the images of a task.
pub const MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024;

/// `_SNIFF_BYTES`: how much of an image `sniff_image_mime` is given.
pub const SNIFF_BYTES: usize = 32;

/// `_BMP_DIB_SIZES`: the sizes that the header after the file header of a bitmap may have.
const BMP_DIB_SIZES: [u32; 7] = [12, 40, 52, 56, 64, 108, 124];

/// `sniff_image_mime`: the MIME type that the first bytes of a file declare, if they declare one
/// of PNG, JPEG, GIF, WebP, BMP or AVIF. SVG is not one of them.
pub fn sniff_image_mime(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if head.starts_with(b"\xff\xd8\xff") {
        return Some("image/jpeg");
    }
    if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP".as_slice()) {
        return Some("image/webp");
    }
    if head.starts_with(b"BM")
        && head
            .get(14..18)
            .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
            .is_some_and(|size| BMP_DIB_SIZES.contains(&u32::from_le_bytes(size)))
    {
        return Some("image/bmp");
    }
    if head.get(4..8) == Some(b"ftyp".as_slice())
        && matches!(head.get(8..12), Some(b"avif" | b"avis"))
    {
        return Some("image/avif");
    }
    None
}
