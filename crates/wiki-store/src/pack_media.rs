//! PACK-003: the images an offline pack carries.
//!
//! A pack with images holds each distinct image once, as the object
//! `media/<sha256>`, and lists them in the canonical index
//! [`MEDIA_INDEX_OBJECT`] (the manifest's attribution object). Licence,
//! creator and attribution stay with each article's `MediaAsset`, so the same
//! image used under two notices keeps both.
//!
//! Installing checks that the pack is complete: every image an article
//! requires is present with the declared format, and nothing else is.
//! A pack without the index is text only, and none of its articles may
//! claim installed image bytes. Reading re-hashes the bytes every time.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use sha2::{Digest, Sha256};
use wiki_model::Article;
use wiki_pack_format::manifest::Object;

/// Directory of image objects inside a pack.
pub const MEDIA_DIR: &str = "media";
/// The canonical image index, declared as the manifest attribution object.
pub const MEDIA_INDEX_OBJECT: &str = "media/index.json";
/// Image formats a pack may carry: browsers decode them without scripts.
/// An SVG must also be in the sanitiser's exact form ([`crate::pack_svg`]),
/// checked when the pack is installed.
pub const PACK_IMAGE_TYPES: [&str; 5] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/svg+xml",
];
const MAX_INDEX_BYTES: u64 = 16 * 1024 * 1024;
/// Content-Security-Policy every app sends with a pack image. An SVG shown
/// as an `<img>` runs nothing and loads nothing anyway; should one ever be
/// opened as a document, this still forbids every script and every load.
pub const PACK_IMAGE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";
/// Largest single image object.
pub const MAX_PACK_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

/// One stored image.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PackImage {
    pub sha256: String,
    pub mime: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackMediaError {
    /// The index is missing, malformed or not in canonical form.
    InvalidIndex,
    /// The media objects do not match the index exactly.
    ObjectMismatch(String),
    /// An article requires an image the pack does not hold (or holds in
    /// another format).
    MissingImage(String),
    /// The pack holds an image no article uses.
    UnusedImage(String),
    /// A pack with images has an article image without bytes.
    IncompleteArticle(String),
    /// A text-only pack claims image bytes or carries media objects.
    UndeclaredMedia,
    /// Declared media count differs from the index.
    CountMismatch,
    /// Stored bytes differ from their name.
    Corrupt,
    /// An SVG is not exactly what the sanitiser makes of it (PACK-003).
    UnsafeSvg(String),
    /// A raster image's bytes are not the format the index declares, or its
    /// header claims an absurd pixel count (TRUST-003: MIME spoofing and
    /// decompression bombs).
    SpoofedImage(String),
    Io(String),
}

/// Whether a pack object is an image or the image index: never an article
/// shard. The installer and every reopening of a snapshot must agree.
pub fn is_media_object(path: &str) -> bool {
    path.starts_with("media/")
}

pub fn media_object_path(sha256: &str) -> String {
    format!("{MEDIA_DIR}/{sha256}")
}

fn sha256_name(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_image(image: &PackImage) -> bool {
    sha256_name(&image.sha256)
        && PACK_IMAGE_TYPES.contains(&image.mime.as_str())
        && image.bytes > 0
        && image.bytes <= MAX_PACK_IMAGE_BYTES
}

/// Canonical index bytes: one entry per digest, sorted by digest.
pub fn encode_media_index(images: &[PackImage]) -> Result<Vec<u8>, PackMediaError> {
    let mut sorted = images.to_vec();
    sorted.sort();
    sorted.dedup();
    if sorted.windows(2).any(|w| w[0].sha256 == w[1].sha256) || !sorted.iter().all(valid_image) {
        return Err(PackMediaError::InvalidIndex);
    }
    let mut out = String::from("{\"version\":1,\"images\":[");
    for (i, image) in sorted.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"sha256\":\"{}\",\"mime\":\"{}\",\"bytes\":{}}}",
            image.sha256, image.mime, image.bytes
        ));
    }
    out.push_str("]}\n");
    Ok(out.into_bytes())
}

/// Parse an index; only the exact canonical encoding is accepted.
pub fn parse_media_index(bytes: &[u8]) -> Result<Vec<PackImage>, PackMediaError> {
    let invalid = || PackMediaError::InvalidIndex;
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if value.get("version").and_then(serde_json::Value::as_u64) != Some(1) {
        return Err(invalid());
    }
    let images = value
        .get("images")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(invalid)?
        .iter()
        .map(|entry| {
            Some(PackImage {
                sha256: entry.get("sha256")?.as_str()?.to_owned(),
                mime: entry.get("mime")?.as_str()?.to_owned(),
                bytes: entry.get("bytes")?.as_u64()?,
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(invalid)?;
    if encode_media_index(&images)? != bytes {
        return Err(invalid());
    }
    Ok(images)
}

/// The images `articles` require, by digest, with the stated format. Fails
/// if one digest is claimed with two formats.
pub fn required_images<'a>(
    articles: impl IntoIterator<Item = &'a Article>,
) -> Result<(BTreeMap<String, String>, Vec<String>), PackMediaError> {
    let mut required = BTreeMap::new();
    let mut without_bytes = Vec::new();
    for article in articles {
        for asset in &article.media {
            match &asset.sha256 {
                Some(digest) => {
                    if let Some(previous) = required.insert(digest.clone(), asset.mime_type.clone())
                    {
                        if previous != asset.mime_type {
                            return Err(PackMediaError::MissingImage(digest.clone()));
                        }
                    }
                }
                None => without_bytes.push(article.title.clone()),
            }
        }
    }
    Ok((required, without_bytes))
}

/// Check a staged pack's images against its manifest and its articles.
///
/// `objects` are the manifest objects (whose bytes staging already
/// verified), `index_object` the declared attribution object, `required`
/// and `without_bytes` come from [`required_images`] over every article.
pub fn check_pack_media(
    staged: &Path,
    objects: &[Object],
    index_object: Option<&str>,
    declared_count: u64,
    required: &BTreeMap<String, String>,
    without_bytes: &[String],
) -> Result<(), PackMediaError> {
    let media_objects: BTreeMap<&str, &Object> = objects
        .iter()
        .filter(|object| is_media_object(&object.path) && object.path != MEDIA_INDEX_OBJECT)
        .map(|object| (object.path.as_str(), object))
        .collect();
    if index_object != Some(MEDIA_INDEX_OBJECT) {
        // Text only (any other attribution object holds text notices):
        // images stay online, and nothing may claim otherwise.
        if !media_objects.is_empty() || !required.is_empty() || declared_count != 0 {
            return Err(PackMediaError::UndeclaredMedia);
        }
        return Ok(());
    }
    if let Some(title) = without_bytes.first() {
        return Err(PackMediaError::IncompleteArticle(title.clone()));
    }
    let images = parse_media_index(&read_bounded(
        &staged.join(MEDIA_INDEX_OBJECT),
        MAX_INDEX_BYTES,
    )?)?;
    if images.len() as u64 != declared_count {
        return Err(PackMediaError::CountMismatch);
    }
    let mut listed = BTreeSet::new();
    for image in &images {
        let path = media_object_path(&image.sha256);
        let object = media_objects
            .get(path.as_str())
            .ok_or_else(|| PackMediaError::ObjectMismatch(path.clone()))?;
        if object.sha256.to_ascii_lowercase() != image.sha256 || object.bytes != image.bytes {
            return Err(PackMediaError::ObjectMismatch(path));
        }
        if image.mime == "image/svg+xml" {
            let limit = crate::pack_svg::MAX_PACK_SVG_BYTES as u64;
            let clean = match read_bounded(&staged.join(&path), limit) {
                Ok(bytes) => crate::pack_svg::is_clean_svg(&bytes),
                Err(PackMediaError::Io(error)) => return Err(PackMediaError::Io(error)),
                Err(_) => false,
            };
            if !clean {
                return Err(PackMediaError::UnsafeSvg(image.sha256.clone()));
            }
        }
        if image.mime != "image/svg+xml" {
            if !raster_file_is(&staged.join(&path), &image.mime)? {
                return Err(PackMediaError::SpoofedImage(image.sha256.clone()));
            }
        }
        listed.insert(path);
        match required.get(&image.sha256) {
            Some(mime) if *mime == image.mime => {}
            Some(_) => return Err(PackMediaError::MissingImage(image.sha256.clone())),
            None => return Err(PackMediaError::UnusedImage(image.sha256.clone())),
        }
    }
    if let Some(extra) = media_objects.keys().find(|path| !listed.contains(**path)) {
        return Err(PackMediaError::ObjectMismatch((*extra).to_owned()));
    }
    if let Some(missing) = required
        .keys()
        .find(|digest| !images.iter().any(|image| &&image.sha256 == digest))
    {
        return Err(PackMediaError::MissingImage(missing.clone()));
    }
    Ok(())
}

/// Most pixels a packed raster image may declare. A tiny file can claim a
/// canvas that takes gigabytes to decode; nothing a pack carries needs more.
const MAX_IMAGE_PIXELS: u64 = 64 * 1024 * 1024;

/// How much of a raster to read to find its dimensions. A JPEG's frame
/// header follows its metadata segments (EXIF, ICC profiles), so it gets a
/// generous window; the other formats state their size in the first bytes.
fn raster_head_bytes(mime: &str) -> u64 {
    if mime == "image/jpeg" {
        JPEG_HEAD_BYTES
    } else {
        32
    }
}

/// Longest prefix searched for a JPEG frame header: the whole of the
/// largest pack image. Metadata may come first, and an embedded ICC
/// profile can be megabytes (seen in enwiki: 1.8 MB before a 500 px
/// frame); the marker walk is bounded by this, never by the claimed sizes.
const JPEG_HEAD_BYTES: u64 = MAX_PACK_IMAGE_BYTES;

fn sane_canvas(width: u64, height: u64) -> bool {
    width > 0 && height > 0 && width * height <= MAX_IMAGE_PIXELS
}

/// `(width, height)` from the first frame header (SOFn) of a JPEG, walking
/// its marker segments from the start. `None` if the markers are malformed
/// or no frame header comes before the scan data or the end of `head`.
fn jpeg_dimensions(head: &[u8]) -> Option<(u64, u64)> {
    if !head.starts_with(b"\xff\xd8") {
        return None;
    }
    let mut at = 2;
    loop {
        if *head.get(at)? != 0xff {
            return None;
        }
        // Any number of 0xff fill bytes may precede a marker code.
        while *head.get(at + 1)? == 0xff {
            at += 1;
        }
        let marker = *head.get(at + 1)?;
        at += 2;
        match marker {
            // Standalone markers carry no length.
            0x01 | 0xd0..=0xd7 => continue,
            // Start of scan or end of image before any frame header.
            0xda | 0xd9 => return None,
            _ => {}
        }
        let length = usize::from(u16::from_be_bytes([*head.get(at)?, *head.get(at + 1)?]));
        if length < 2 {
            return None;
        }
        let is_frame = matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
        if is_frame {
            if length < 7 {
                return None;
            }
            let height = u16::from_be_bytes([*head.get(at + 3)?, *head.get(at + 4)?]);
            let width = u16::from_be_bytes([*head.get(at + 5)?, *head.get(at + 6)?]);
            return Some((u64::from(width), u64::from(height)));
        }
        at += length;
    }
}

/// `(width, height)` of a WebP from its first chunk: lossy `VP8 `,
/// lossless `VP8L` or extended `VP8X` (which states the canvas size).
fn webp_dimensions(head: &[u8]) -> Option<(u64, u64)> {
    let byte = |i: usize| head.get(i).copied().map(u64::from);
    match head.get(12..16)? {
        b"VP8 " => {
            // Frame tag (3 bytes), start code, then 14-bit width and height.
            if head.get(23..26)? != b"\x9d\x01\x2a" {
                return None;
            }
            let width = (byte(26)? | (byte(27)? << 8)) & 0x3fff;
            let height = (byte(28)? | (byte(29)? << 8)) & 0x3fff;
            Some((width, height))
        }
        b"VP8L" => {
            if byte(20)? != 0x2f {
                return None;
            }
            let bits = byte(21)? | (byte(22)? << 8) | (byte(23)? << 16) | (byte(24)? << 24);
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8X" => {
            let width = (byte(24)? | (byte(25)? << 8) | (byte(26)? << 16)) + 1;
            let height = (byte(27)? | (byte(28)? << 8) | (byte(29)? << 16)) + 1;
            Some((width, height))
        }
        _ => None,
    }
}

/// Whether a stored raster object is the declared `mime`, with a sane
/// pixel count ([`raster_header_is`] over the bytes it needs).
fn raster_file_is(path: &Path, mime: &str) -> Result<bool, PackMediaError> {
    let head = read_head(path, raster_head_bytes(mime))?;
    Ok(raster_header_is(mime, &head))
}

fn read_head(path: &Path, count: u64) -> Result<Vec<u8>, PackMediaError> {
    let io = |error: io::Error| PackMediaError::Io(error.to_string());
    let mut head = Vec::new();
    File::open(path)
        .map_err(io)?
        .take(count)
        .read_to_end(&mut head)
        .map_err(io)?;
    Ok(head)
}

/// Whether `head` (the first bytes of an object) is the file signature of
/// the declared raster `mime`, with a sane pixel count where the header
/// states one. Browsers sniff and decode by content, so the declared type
/// alone cannot be trusted.
fn raster_header_is(mime: &str, head: &[u8]) -> bool {
    match mime {
        "image/png" => {
            // Signature, then a 13-byte IHDR chunk with the dimensions.
            head.len() >= 24
                && head.starts_with(b"\x89PNG\r\n\x1a\n")
                && head[8..16] == *b"\0\0\0\x0dIHDR"
                && {
                    let width = u64::from(u32::from_be_bytes(head[16..20].try_into().unwrap()));
                    let height = u64::from(u32::from_be_bytes(head[20..24].try_into().unwrap()));
                    width > 0 && height > 0 && width * height <= MAX_IMAGE_PIXELS
                }
        }
        "image/jpeg" => {
            head.starts_with(b"\xff\xd8\xff")
                && jpeg_dimensions(head).is_some_and(|(w, h)| sane_canvas(w, h))
        }
        "image/gif" => {
            (head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a")) && head.len() >= 10 && {
                let width = u64::from(u16::from_le_bytes([head[6], head[7]]));
                let height = u64::from(u16::from_le_bytes([head[8], head[9]]));
                width > 0 && height > 0 && width * height <= MAX_IMAGE_PIXELS
            }
        }
        "image/webp" => {
            head.len() >= 12
                && head.starts_with(b"RIFF")
                && head[8..12] == *b"WEBP"
                && webp_dimensions(head).is_some_and(|(w, h)| sane_canvas(w, h))
        }
        _ => false,
    }
}

fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, PackMediaError> {
    let io = |error: io::Error| PackMediaError::Io(error.to_string());
    let file = File::open(path).map_err(io)?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(io)?;
    if bytes.len() as u64 > limit {
        return Err(PackMediaError::InvalidIndex);
    }
    Ok(bytes)
}

/// Read one image of an installed snapshot: `None` if the snapshot holds no
/// such image. The bytes are re-hashed against their name on every read.
pub fn read_pack_image(
    snapshot: &Path,
    sha256: &str,
) -> Result<Option<(String, Vec<u8>)>, PackMediaError> {
    if !sha256_name(sha256) {
        return Ok(None);
    }
    let index_path = snapshot.join(MEDIA_INDEX_OBJECT);
    if !index_path.is_file() {
        return Ok(None);
    }
    let images = parse_media_index(&read_bounded(&index_path, MAX_INDEX_BYTES)?)?;
    let Some(image) = images.into_iter().find(|image| image.sha256 == sha256) else {
        return Ok(None);
    };
    // Packs installed before sharing keep their own copy (MOBPACK-002).
    let own = snapshot.join(media_object_path(sha256));
    let path = match crate::shared_media::shared_image_path(snapshot, sha256) {
        Some(shared) if !own.exists() => shared,
        _ => own,
    };
    let bytes = read_bounded(&path, MAX_PACK_IMAGE_BYTES)?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual != sha256 || bytes.len() as u64 != image.bytes {
        return Err(PackMediaError::Corrupt);
    }
    Ok(Some((image.mime, bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_android_app_sends_the_same_image_csp() {
        let reader = include_str!(
            "../../../android/app/src/main/java/org/foundationlibrary/reader/ArticleReader.kt"
        );
        assert!(reader.contains(&format!(
            "internal const val PACK_IMAGE_CSP = \"{PACK_IMAGE_CSP}\""
        )));
    }

    fn image(seed: u8, mime: &str) -> (PackImage, Vec<u8>) {
        // A real file signature (the installer sniffs raster formats), then
        // seed-specific padding so each image has its own digest.
        let mut bytes = match mime {
            "image/png" => b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01".to_vec(),
            "image/jpeg" => b"\xff\xd8\xff\xe0".to_vec(),
            _ => Vec::new(),
        };
        bytes.extend_from_slice(&[seed; 10]);
        let sha256 = format!("{:x}", Sha256::digest(&bytes));
        (
            PackImage {
                sha256,
                mime: mime.into(),
                bytes: bytes.len() as u64,
            },
            bytes,
        )
    }

    #[test]
    fn raster_bytes_must_be_the_declared_format_with_sane_dimensions() {
        let png = |w: u32, h: u32| {
            let mut head = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            head.extend_from_slice(&w.to_be_bytes());
            head.extend_from_slice(&h.to_be_bytes());
            head
        };
        assert!(raster_header_is("image/png", &png(1, 1)));
        assert!(raster_header_is("image/png", &png(8192, 8192)));
        // A header-sized file declaring a canvas that needs gigabytes.
        assert!(!raster_header_is("image/png", &png(100_000, 100_000)));
        assert!(!raster_header_is("image/png", &png(u32::MAX, u32::MAX)));
        assert!(!raster_header_is("image/png", &png(0, 10)));
        assert!(!raster_header_is("image/png", &png(1, 1)[..23]));
        assert!(!raster_header_is("image/jpeg", &png(1, 1)));
        // A bare signature no longer passes: the frame header must be found.
        assert!(!raster_header_is("image/jpeg", b"\xff\xd8\xff\xe0"));
        assert!(raster_header_is("image/gif", b"GIF89a\x01\0\x01\0"));
        assert!(!raster_header_is("image/gif", b"GIF89a\xff\xff\xff\xff"));
        assert!(!raster_header_is("image/gif", b"GIF89a"));
        assert!(!raster_header_is("image/webp", b"RIFF\0\0\0\0WEBPVP8 "));
        assert!(!raster_header_is("image/webp", b"RIFF\0\0\0\0WAVEfmt "));
        for hostile in [
            &b"<!doctype html><script>1</script>"[..],
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            b"#!/bin/sh\n",
            b"",
        ] {
            for mime in ["image/png", "image/jpeg", "image/gif", "image/webp"] {
                assert!(!raster_header_is(mime, hostile));
            }
        }
        assert!(!raster_header_is("text/html", b"<html>"));
    }

    /// Heads of real files from ffmpeg 7 (`-f lavfi -i color=red:s=300x200`):
    /// a baseline JPEG up to its frame header, lossless and lossy WebP.
    const REAL_JPEG_HEAD: &[u8] = b"\xff\xd8\xff\xe0\x00\x10\x4a\x46\x49\x46\x00\x01\x02\x00\x00\x01\x00\x01\x00\x00\xff\xfe\x00\x10\x4c\x61\x76\x63\x36\x31\x2e\x31\x39\x2e\x31\x30\x31\x00\xff\xdb\x00\x43\x00\x08\x04\x04\x04\x04\x04\x05\x05\x05\x05\x05\x05\x06\x06\x06\x06\x06\x06\x06\x06\x06\x06\x06\x06\x06\x07\x07\x07\x08\x08\x08\x07\x07\x07\x06\x06\x07\x07\x08\x08\x08\x08\x09\x09\x09\x08\x08\x08\x08\x09\x09\x0a\x0a\x0a\x0c\x0c\x0b\x0b\x0e\x0e\x0e\x11\x11\x14\xff\xc4\x00\x4d\x00\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x06\x01\x01\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x06\x07\x10\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x11\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\xff\xc0\x00\x11\x08\x00\xc8\x01\x2c\x03\x01";
    const REAL_WEBP_LOSSLESS: &[u8] = b"\x52\x49\x46\x46\x24\x00\x00\x00\x57\x45\x42\x50\x56\x50\x38\x4c\x17\x00\x00\x00\x2f\x2b\xc1\x31\x00\x07\x10\xf5\x8f\xfe\x07\x00";
    const REAL_WEBP_LOSSY: &[u8] = b"\x52\x49\x46\x46\xd8\x00\x00\x00\x57\x45\x42\x50\x56\x50\x38\x20\xcc\x00\x00\x00\xd0\x10\x00\x9d\x01\x2a\x2c\x01\xc8\x00\x3e\x91";

    #[test]
    fn jpeg_and_webp_dimensions_are_read_and_capped() {
        assert_eq!(jpeg_dimensions(REAL_JPEG_HEAD), Some((300, 200)));
        assert_eq!(webp_dimensions(REAL_WEBP_LOSSLESS), Some((300, 200)));
        assert_eq!(webp_dimensions(REAL_WEBP_LOSSY), Some((300, 200)));
        for (mime, head) in [
            ("image/jpeg", REAL_JPEG_HEAD),
            ("image/webp", REAL_WEBP_LOSSLESS),
            ("image/webp", REAL_WEBP_LOSSY),
        ] {
            assert!(raster_header_is(mime, head), "{mime}");
        }

        // A JPEG whose frame header declares 65,535 x 65,535 pixels.
        let mut bomb = REAL_JPEG_HEAD.to_vec();
        let sof = bomb.len() - 11;
        bomb[sof + 5..sof + 9].copy_from_slice(&[0xff, 0xff, 0xff, 0xff]);
        assert_eq!(jpeg_dimensions(&bomb), Some((65_535, 65_535)));
        assert!(!raster_header_is("image/jpeg", &bomb));
        // Zero height (defined later by a DNL marker) is refused too.
        let mut zero = REAL_JPEG_HEAD.to_vec();
        zero[sof + 5..sof + 7].copy_from_slice(&[0, 0]);
        assert!(!raster_header_is("image/jpeg", &zero));
        // Fill bytes before a marker are allowed.
        let mut filled = REAL_JPEG_HEAD[..2].to_vec();
        filled.extend_from_slice(&[0xff, 0xff]);
        filled.extend_from_slice(&REAL_JPEG_HEAD[2..]);
        assert_eq!(jpeg_dimensions(&filled), Some((300, 200)));
        // Scan data, a broken marker or a cut-off header before any frame.
        assert_eq!(jpeg_dimensions(b"\xff\xd8\xff\xda\0\x02"), None);
        assert_eq!(jpeg_dimensions(b"\xff\xd8\x00\xe0"), None);
        assert_eq!(jpeg_dimensions(b"\xff\xd8\xff\xe0\0\x01"), None);
        assert_eq!(jpeg_dimensions(&REAL_JPEG_HEAD[..sof + 8]), None);
        // An APP segment claiming to run past the window never finds a frame.
        assert_eq!(jpeg_dimensions(b"\xff\xd8\xff\xe1\xff\xff"), None);

        // enwiki 2026-12-07, packs 10 and 11 of the maths series: a 500 px
        // JPEG with a 1.8 MB ICC profile in 28 APP2 segments, so its frame
        // header starts past the first MiB. It is a valid image.
        let mut profiled = REAL_JPEG_HEAD[..2].to_vec();
        for _ in 0..28 {
            profiled.extend_from_slice(b"\xff\xe2\xff\xff");
            profiled.extend(std::iter::repeat_n(0x5a, 0xffff - 2));
        }
        profiled.extend_from_slice(&REAL_JPEG_HEAD[2..]);
        assert!(profiled.len() > 1024 * 1024 + REAL_JPEG_HEAD.len());
        let dir = std::env::temp_dir().join(format!(
            "pack-media-profiled-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let object = dir.join("profiled.jpg");
        std::fs::write(&object, &profiled).unwrap();
        assert_eq!(raster_file_is(&object, "image/jpeg"), Ok(true));
        // Still refused: the same file with a bomb's frame header.
        let at = profiled.len() - 11;
        profiled[at + 5..at + 9].copy_from_slice(&[0xff, 0xff, 0xff, 0xff]);
        std::fs::write(&object, &profiled).unwrap();
        assert_eq!(raster_file_is(&object, "image/jpeg"), Ok(false));
        std::fs::remove_dir_all(&dir).ok();

        // Lossless WebP: 14-bit width-1 and height-1 at their maximum.
        let mut big = REAL_WEBP_LOSSLESS.to_vec();
        big[21..25].copy_from_slice(&[0xff, 0xff, 0xff, 0x0f]);
        assert_eq!(webp_dimensions(&big), Some((16_384, 16_384)));
        assert!(!raster_header_is("image/webp", &big));
        // Lossy WebP at 16,383 x 16,383.
        let mut big = REAL_WEBP_LOSSY.to_vec();
        big[26..30].copy_from_slice(&[0xff, 0x3f, 0xff, 0x3f]);
        assert!(!raster_header_is("image/webp", &big));
        let mut bad_start = REAL_WEBP_LOSSY.to_vec();
        bad_start[23] = 0;
        assert_eq!(webp_dimensions(&bad_start), None);
        // Extended WebP with a 16-million-pixel-wide canvas.
        let mut vp8x = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
        vp8x.extend_from_slice(&[0xff, 0xff, 0xff, 0, 0, 0]);
        assert_eq!(webp_dimensions(&vp8x), Some((16_777_216, 1)));
        assert!(
            raster_header_is("image/webp", &vp8x),
            "16.7 Mpx is within the cap"
        );
        vp8x[27] = 0x10;
        assert!(!raster_header_is("image/webp", &vp8x));
    }

    #[test]
    fn the_index_has_one_canonical_form() {
        let (a, _) = image(1, "image/png");
        let (b, _) = image(2, "image/jpeg");
        let encoded = encode_media_index(&[b.clone(), a.clone(), a.clone()]).unwrap();
        assert_eq!(parse_media_index(&encoded).unwrap().len(), 2);
        let spaced = String::from_utf8(encoded.clone())
            .unwrap()
            .replace(",\"mime\"", ", \"mime\"");
        assert_eq!(
            parse_media_index(spaced.as_bytes()),
            Err(PackMediaError::InvalidIndex)
        );
        // SVG may be listed; its markup is checked when installed
        // (`check_pack_media`, wiki-ffi `a_pack_with_an_unsanitised_svg_is_refused`).
        let svg = PackImage {
            mime: "image/svg+xml".into(),
            ..a.clone()
        };
        assert!(encode_media_index(&[svg]).is_ok());
        let html = PackImage {
            mime: "text/html".into(),
            ..a.clone()
        };
        assert_eq!(
            encode_media_index(&[html]),
            Err(PackMediaError::InvalidIndex),
            "no markup other than SVG in packs"
        );
        let conflicting = PackImage {
            mime: "image/gif".into(),
            ..a
        };
        assert!(encode_media_index(&[conflicting, image(1, "image/png").0]).is_err());
    }

    fn object(image: &PackImage) -> Object {
        Object {
            path: media_object_path(&image.sha256),
            sha256: image.sha256.clone(),
            bytes: image.bytes,
        }
    }

    #[test]
    fn a_pack_must_hold_exactly_the_images_its_articles_require() {
        let dir =
            std::env::temp_dir().join(format!("pack-media-{}-{}", std::process::id(), line!()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(MEDIA_DIR)).unwrap();
        let (a, a_bytes) = image(1, "image/png");
        let (b, _) = image(2, "image/jpeg");
        std::fs::write(
            dir.join(MEDIA_INDEX_OBJECT),
            encode_media_index(&[a.clone()]).unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join(media_object_path(&a.sha256)), &a_bytes).unwrap();
        let objects = vec![object(&a)];
        let needs = |list: &[&PackImage]| {
            list.iter()
                .map(|i| (i.sha256.clone(), i.mime.clone()))
                .collect::<BTreeMap<_, _>>()
        };
        let check = |objects: &[Object], count, required: &BTreeMap<_, _>, without: &[String]| {
            check_pack_media(
                &dir,
                objects,
                Some(MEDIA_INDEX_OBJECT),
                count,
                required,
                without,
            )
        };
        assert_eq!(check(&objects, 1, &needs(&[&a]), &[]), Ok(()));
        assert_eq!(
            check(&objects, 1, &needs(&[&a, &b]), &[]),
            Err(PackMediaError::MissingImage(b.sha256.clone()))
        );
        assert_eq!(
            check(&objects, 1, &BTreeMap::new(), &[]),
            Err(PackMediaError::UnusedImage(a.sha256.clone()))
        );
        let as_jpeg = BTreeMap::from([(a.sha256.clone(), "image/jpeg".to_owned())]);
        assert!(matches!(
            check(&objects, 1, &as_jpeg, &[]),
            Err(PackMediaError::MissingImage(_))
        ));
        assert_eq!(
            check(&objects, 1, &needs(&[&a]), &["Hypotenuse".into()]),
            Err(PackMediaError::IncompleteArticle("Hypotenuse".into()))
        );
        assert_eq!(
            check(&objects, 2, &needs(&[&a]), &[]),
            Err(PackMediaError::CountMismatch)
        );
        let extra = vec![object(&a), object(&b)];
        assert!(matches!(
            check(&extra, 1, &needs(&[&a]), &[]),
            Err(PackMediaError::ObjectMismatch(_))
        ));
        // Text-only packs may not carry or claim images.
        assert_eq!(
            check_pack_media(&dir, &objects, None, 0, &BTreeMap::new(), &[]),
            Err(PackMediaError::UndeclaredMedia)
        );
        assert_eq!(
            check_pack_media(&dir, &[], None, 0, &needs(&[&a]), &[]),
            Err(PackMediaError::UndeclaredMedia)
        );
        assert_eq!(
            check_pack_media(&dir, &[], None, 0, &BTreeMap::new(), &["T".into()]),
            Ok(())
        );

        // Reading re-hashes.
        let (mime, bytes) = read_pack_image(&dir, &a.sha256).unwrap().unwrap();
        assert_eq!((mime.as_str(), bytes), ("image/png", a_bytes));
        assert_eq!(read_pack_image(&dir, &b.sha256), Ok(None));
        assert_eq!(read_pack_image(&dir, "../index.json"), Ok(None));
        std::fs::write(dir.join(media_object_path(&a.sha256)), vec![9u8; 10]).unwrap();
        assert_eq!(
            read_pack_image(&dir, &a.sha256),
            Err(PackMediaError::Corrupt)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
