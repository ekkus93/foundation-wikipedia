//! PACK-003: which bytes to download for each image an article requires,
//! and how to check them before they go into a pack.
//!
//! The `imageinfo` reply (requested with `size|sha1` and
//! [`OFFLINE_IMAGE_WIDTH`]) is untrusted. For each file:
//!
//! * a PNG, JPEG, GIF or WebP no wider than [`OFFLINE_IMAGE_WIDTH`] is
//!   downloaded as the original, and must match Wikimedia's stated size and
//!   SHA-1;
//! * an SVG up to [`MAX_SVG_SOURCE_BYTES`] is downloaded as the original,
//!   checked against Wikimedia's size and SHA-1, so the pack builder can keep
//!   it as a vector once sanitised (`wiki_store::pack_svg`). Its 1280 px
//!   rendering is the [`ImageDownload::fallback`] for an SVG the sanitiser
//!   refuses;
//! * anything else — a larger SVG, a wider raster, TIFF, PDF, a video
//!   still — is downloaded as Wikimedia's own rendering at that width.
//!   Wikimedia states no hash for a rendering, so only TLS to the fixed
//!   media hosts, the size cap and the file signature check it. Wikimedia's
//!   thumbnail service picks the format from `Accept` (it serves WebP behind
//!   a `.png` URL when WebP is accepted); WebP is preferred as the smallest,
//!   and the stored format is whatever the bytes' own signature says.
//!
//! An original must start with the signature of its stated format, and any
//! download must be PNG, JPEG, GIF or WebP, so a mislabelled or substituted
//! reply is refused.

use serde_json::Value;
use sha1::{Digest, Sha1};

use crate::online_requests::OFFLINE_IMAGE_WIDTH;
use crate::rendered_media::{image_infos, MediaMetadataError};

/// Largest image accepted into a pack.
pub const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
/// Largest GIF original downloaded. An animation that large is packed as
/// its first frame (`wiki_pack_builder::image_reencode`), well under the
/// pack's own image limit; some, such as `File:120-cell.gif` (254 px, 9 MB),
/// are narrower than any rendering, so only the original can be packed.
pub const MAX_GIF_SOURCE_BYTES: usize = 32 * 1024 * 1024;
/// Largest GIF rendering downloaded. Wikimedia renders some animations at
/// full length: enwiki *Fluorescence*'s `File:Fluorescent Coral Movie.gif`
/// is 44.6 MB at 500 px (65 MB original). It too is packed as a still
/// (PACK-005, 2026-12-08). An original over [`MAX_GIF_SOURCE_BYTES`] still
/// prefers a narrower rendering, which is usually far smaller.
pub const MAX_GIF_RENDERING_BYTES: usize = 128 * 1024 * 1024;
/// Largest SVG original downloaded to be kept as a vector.
pub const MAX_SVG_SOURCE_BYTES: u64 = 4 * 1024 * 1024;
/// Largest web-raster original packed in place of a rendering Wikimedia
/// cannot serve (PACK-005): a small original costs little over its
/// rendering.
pub const MAX_ORIGINAL_FALLBACK_BYTES: u64 = 2 * 1024 * 1024;
const SVG: &str = "image/svg+xml";

/// Hosts Wikimedia serves file bytes from.
const MEDIA_HOSTS: [&str; 2] = ["upload.wikimedia.org", "thumb.wikimedia.org"];

/// Fetches image bytes. Implementations must accept only URLs for which
/// [`media_url_allowed`] holds, never follow redirects and keep TLS checks.
pub trait MediaFileTransport {
    type Error;
    /// `accept` is the HTTP `Accept` value, [`ImageDownload::accept`].
    fn get_media(
        &mut self,
        url: &str,
        accept: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, Self::Error>;

    /// True if `error` means the reply was larger than the `max_bytes`
    /// asked for. A pack build leaves such an image out of its article
    /// instead of failing (PACK-005).
    fn is_too_large(_error: &Self::Error) -> bool {
        false
    }

    /// True if `error` is the media host's definite answer that it will not
    /// serve this file, now or on retry: an HTTP client error other than a
    /// timeout (408) or a rate limit (429). Wikimedia's thumbnailer answers
    /// 422 for originals it cannot scale. Server errors and failures to
    /// reach the host are never refusals.
    fn is_refused(_error: &Self::Error) -> bool {
        false
    }
}

/// `Accept` for a rendering: WebP first, any other pack format allowed.
pub const RENDERING_ACCEPT: &str = "image/webp, image/png;q=0.9, image/jpeg;q=0.9, image/gif;q=0.9";

/// One image to download for a pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageDownload {
    /// `File:` title as requested.
    pub file_title: String,
    /// Canonical media URL (no query or fragment).
    pub url: String,
    /// For an original: its format, size and Wikimedia's SHA-1. `None`
    /// for a rendering, whose format is negotiated.
    pub expected: Option<Original>,
    /// For an SVG original: its rendering's URL, used if the SVG cannot be
    /// kept as a vector.
    pub fallback: Option<String>,
    /// For a rendering of a small web-raster original: the original's URL
    /// and expected format, size and SHA-1, packed if Wikimedia cannot
    /// serve the rendering (its thumbnailer fails on some files).
    pub original: Option<(String, Original)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Original {
    pub mime: &'static str,
    pub sha1: String,
    pub size: u64,
}

impl ImageDownload {
    /// Most bytes this download may be: a GIF, original or rendering, may
    /// be larger than other images, because a large animation is packed as
    /// a still; a GIF rendering may be larger again.
    pub fn max_bytes(&self) -> usize {
        match &self.expected {
            Some(original) if original.mime == "image/gif" => MAX_GIF_SOURCE_BYTES,
            None if rendering_mime(&self.url) == Some("image/gif") => MAX_GIF_RENDERING_BYTES,
            _ => MAX_IMAGE_BYTES,
        }
    }

    /// The `Accept` value to request this download with.
    pub fn accept(&self) -> &'static str {
        self.expected
            .as_ref()
            .map_or(RENDERING_ACCEPT, |original| original.mime)
    }

    /// The rendering to download instead of an SVG original.
    pub fn fallback_download(&self) -> Option<ImageDownload> {
        Some(ImageDownload {
            file_title: self.file_title.clone(),
            url: self.fallback.clone()?,
            expected: None,
            fallback: None,
            original: None,
        })
    }

    /// The original to download instead of a rendering that failed.
    pub fn original_download(&self) -> Option<ImageDownload> {
        let (url, original) = self.original.clone()?;
        Some(ImageDownload {
            file_title: self.file_title.clone(),
            url,
            expected: Some(original),
            fallback: None,
            original: None,
        })
    }

    /// Whether this is an SVG original, to be sanitised before packing.
    pub fn is_svg_original(&self) -> bool {
        self.expected
            .as_ref()
            .is_some_and(|original| original.mime == SVG)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageDownloadError {
    Metadata(MediaMetadataError),
    /// The file has no usable original or rendering URL.
    NoUsableUrl(String),
    TooLarge,
    /// Bytes do not start with the claimed format's signature.
    WrongFormat,
    /// Size or SHA-1 differs from what Wikimedia states.
    DigestMismatch,
}

/// A canonical media URL: HTTPS on a Wikimedia media host, a
/// `/wikipedia/<wiki>/…` path of safe characters, nothing else.
pub fn media_url_allowed(candidate: &str) -> bool {
    let Ok(url) = url::Url::parse(candidate) else {
        return false;
    };
    let path = url.path();
    url.scheme() == "https"
        && url
            .host_str()
            .is_some_and(|host| MEDIA_HOSTS.contains(&host))
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.as_str() == candidate
        && path.len() <= 1024
        && path.starts_with("/wikipedia/")
        && !path.contains("/../")
        && !path.contains("//")
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/%-_.,()!~'".contains(&b))
}

/// The URL without tracking parameters, if it is an allowed media URL.
fn canonical_media_url(raw: &str) -> Option<String> {
    let mut url = url::Url::parse(raw).ok()?;
    url.set_query(None);
    url.set_fragment(None);
    let url = String::from(url);
    media_url_allowed(&url).then_some(url)
}

/// A web-raster original's rendering at the largest standard width below
/// `width`, by Wikimedia's thumbnail path for `original`.
fn narrower_rendering(file: &str, original: &str, width: u64) -> Option<ImageDownload> {
    let render = crate::online_requests::OFFLINE_IMAGE_WIDTHS
        .into_iter()
        .rev()
        .find(|standard| u64::from(*standard) < width)?;
    let path = original.strip_prefix("https://upload.wikimedia.org/wikipedia/")?;
    let (wiki, rest) = path.split_once('/')?;
    let name = rest.rsplit('/').next()?;
    let url = canonical_media_url(&format!(
        "https://thumb.wikimedia.org/wikipedia/{wiki}/thumb/{rest}/{render}px-{name}"
    ))?;
    rendering_mime(&url)?;
    Some(ImageDownload {
        file_title: file.to_owned(),
        url,
        expected: None,
        fallback: None,
        original: None,
    })
}

fn web_raster(mime: &str) -> Option<&'static str> {
    ["image/png", "image/jpeg", "image/gif", "image/webp"]
        .into_iter()
        .find(|known| *known == mime)
}

fn rendering_mime(url: &str) -> Option<&'static str> {
    let extension = url.rsplit_once('.')?.1.to_ascii_lowercase();
    match extension.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

fn hex_sha1(value: &str) -> Option<String> {
    (value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}

/// What to download for each of `files`, in the same order.
pub fn parse_image_downloads(
    body: &str,
    files: &[String],
) -> Result<Vec<ImageDownload>, ImageDownloadError> {
    parse_image_downloads_at(body, files, OFFLINE_IMAGE_WIDTH)
}

/// [`parse_image_downloads`] for a reply requested at `width`: a raster
/// wider than `width` is downloaded as its rendering.
pub fn parse_image_downloads_at(
    body: &str,
    files: &[String],
    width: u32,
) -> Result<Vec<ImageDownload>, ImageDownloadError> {
    let infos = image_infos(body, files).map_err(ImageDownloadError::Metadata)?;
    files
        .iter()
        .zip(&infos)
        .map(|(file, info)| choose(file, info, width))
        .collect()
}

fn choose(file: &str, info: &Value, max_width: u32) -> Result<ImageDownload, ImageDownloadError> {
    let unusable = || ImageDownloadError::NoUsableUrl(file.to_owned());
    let mime = info.get("mime").and_then(Value::as_str).unwrap_or("");
    let width = info.get("width").and_then(Value::as_u64).unwrap_or(0);
    if let Some(mime) = web_raster(mime) {
        if width > 0 && width <= u64::from(max_width) {
            let url = info
                .get("url")
                .and_then(Value::as_str)
                .and_then(canonical_media_url)
                .ok_or_else(unusable)?;
            let sha1 = info
                .get("sha1")
                .and_then(Value::as_str)
                .and_then(hex_sha1)
                .ok_or_else(unusable)?;
            let size = info.get("size").and_then(Value::as_u64).filter(|size| {
                let cap = if mime == "image/gif" {
                    MAX_GIF_SOURCE_BYTES
                } else {
                    MAX_IMAGE_BYTES
                };
                *size > 0 && *size <= cap as u64
            });
            let Some(size) = size else {
                // Too large to pack as it is: its largest standard rendering
                // narrower than it, if any (enwiki *Mandelbrot set*: a
                // 480 px, 80.7 MB animation, rendered at 330 px as a 33 KB
                // still).
                return narrower_rendering(file, &url, width).ok_or(ImageDownloadError::TooLarge);
            };
            return Ok(ImageDownload {
                file_title: file.to_owned(),
                url,
                expected: Some(Original { mime, sha1, size }),
                fallback: None,
                original: None,
            });
        }
    }
    let rendering = info
        .get("thumburl")
        .and_then(Value::as_str)
        .and_then(canonical_media_url)
        .ok_or_else(unusable)?;
    // A rendering URL names a raster format even though the reply may differ.
    rendering_mime(&rendering).ok_or_else(unusable)?;
    let size = info.get("size").and_then(Value::as_u64).unwrap_or(0);
    if mime == SVG && size > 0 && size <= MAX_SVG_SOURCE_BYTES {
        let original = info
            .get("url")
            .and_then(Value::as_str)
            .and_then(canonical_media_url)
            .filter(|url| url.to_ascii_lowercase().ends_with(".svg"));
        let sha1 = info.get("sha1").and_then(Value::as_str).and_then(hex_sha1);
        if let (Some(url), Some(sha1)) = (original, sha1) {
            return Ok(ImageDownload {
                file_title: file.to_owned(),
                url,
                expected: Some(Original {
                    mime: SVG,
                    sha1,
                    size,
                }),
                fallback: Some(rendering),
                original: None,
            });
        }
    }
    // A wide but small web raster: its original, if the rendering fails. A
    // GIF may be larger: a large animation is packed as its first frame.
    let fallback_cap = if mime == "image/gif" {
        MAX_GIF_SOURCE_BYTES as u64
    } else {
        MAX_ORIGINAL_FALLBACK_BYTES
    };
    let original = web_raster(mime)
        .filter(|_| size > 0 && size <= fallback_cap)
        .and_then(|mime| {
            let url = info
                .get("url")
                .and_then(Value::as_str)
                .and_then(canonical_media_url)?;
            let sha1 = info
                .get("sha1")
                .and_then(Value::as_str)
                .and_then(hex_sha1)?;
            Some((url, Original { mime, sha1, size }))
        });
    Ok(ImageDownload {
        file_title: file.to_owned(),
        url: rendering,
        expected: None,
        fallback: None,
        original,
    })
}

/// The pack format `bytes` start with, by file signature.
pub fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// Check downloaded bytes against what was asked for; returns their format.
pub fn verify_image(
    download: &ImageDownload,
    bytes: &[u8],
) -> Result<&'static str, ImageDownloadError> {
    if bytes.len() > download.max_bytes() {
        return Err(ImageDownloadError::TooLarge);
    }
    // An SVG has no signature; its hash identifies it, and the pack
    // builder's sanitiser decides whether it is kept.
    let mime = match &download.expected {
        Some(original) if original.mime == SVG => SVG,
        _ => sniff_image(bytes).ok_or(ImageDownloadError::WrongFormat)?,
    };
    if let Some(original) = &download.expected {
        if mime != original.mime {
            return Err(ImageDownloadError::WrongFormat);
        }
        let actual = hex(&Sha1::digest(bytes));
        if bytes.len() as u64 != original.size || actual != original.sha1 {
            return Err(ImageDownloadError::DigestMismatch);
        }
    }
    Ok(mime)
}

/// The file name a Wikimedia media URL serves, with underscores, e.g.
/// `Hypotenuse.svg` for both `…/commons/8/8a/Hypotenuse.svg` and
/// `…/commons/thumb/8/8a/Hypotenuse.svg/250px-Hypotenuse.svg.png`.
/// Accepts protocol-relative `//host/…` sources as found in article HTML.
pub fn media_file_name(src: &str) -> Option<String> {
    let absolute = if src.starts_with("//") {
        format!("https:{src}")
    } else {
        src.to_owned()
    };
    let url = url::Url::parse(&absolute).ok()?;
    if url.scheme() != "https" || !url.host_str().is_some_and(|h| MEDIA_HOSTS.contains(&h)) {
        return None;
    }
    let mut segments = url.path_segments()?;
    if segments.next()? != "wikipedia" {
        return None;
    }
    segments.next()?; // wiki, e.g. commons or en
    let mut rest: Vec<&str> = segments.collect();
    if rest.first() == Some(&"thumb") {
        rest.remove(0);
    }
    // Two hash directories, then the file name.
    let (a, b, name) = (rest.first()?, rest.get(1)?, rest.get(2)?);
    let hashed = a.len() == 1 && b.len() == 2 && b.starts_with(a);
    let name = percent_decode(name)?;
    (hashed && !name.is_empty() && !name.contains('/')).then_some(name)
}

/// `File:Some name.svg` → `Some_name.svg`, to compare with [`media_file_name`].
pub fn file_title_key(file_title: &str) -> String {
    file_title
        .trim_start_matches("File:")
        .trim()
        .replace(' ', "_")
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HYPOTENUSE_IMAGES: &str =
        include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.images.json");

    fn files() -> Vec<String> {
        [
            "File:Hypotenuse.svg",
            "File:Pythagorean.svg",
            "File:Trigono sine en2.svg",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    #[test]
    fn real_svg_files_download_as_originals_with_a_rendering_to_fall_back_to() {
        let downloads = parse_image_downloads(HYPOTENUSE_IMAGES, &files()).unwrap();
        assert_eq!(downloads.len(), 3);
        assert_eq!(
            downloads[0].url,
            "https://upload.wikimedia.org/wikipedia/commons/8/8a/Hypotenuse.svg"
        );
        assert_eq!(
            downloads[0].expected,
            Some(Original {
                mime: "image/svg+xml",
                sha1: "d9045306eb0ba275ad86d5ba8a238cca61a3c6dd".into(),
                size: 3328,
            })
        );
        assert_eq!(
            downloads[0].fallback.as_deref(),
            Some("https://thumb.wikimedia.org/wikipedia/commons/thumb/8/8a/Hypotenuse.svg/1280px-Hypotenuse.svg.png")
        );
        for (download, file) in downloads.iter().zip(files()) {
            assert_eq!(download.file_title, file);
            assert!(download.is_svg_original());
            assert_eq!(download.accept(), "image/svg+xml");
            let rendering = download.fallback_download().unwrap();
            assert_eq!(rendering.expected, None, "a rendering has no stated hash");
            assert_eq!(rendering.accept(), RENDERING_ACCEPT);
            for url in [&download.url, &rendering.url] {
                assert!(media_url_allowed(url));
                assert_eq!(
                    media_file_name(url),
                    Some(file_title_key(&file)),
                    "both map back to the file"
                );
            }
        }
        // The committed original matches Wikimedia's stated hash; a changed
        // byte does not.
        let original = include_bytes!("../../../fixtures/wikimedia/commonswiki/Hypotenuse.svg");
        assert_eq!(verify_image(&downloads[0], original), Ok("image/svg+xml"));
        let mut changed = original.to_vec();
        changed[100] ^= 1;
        assert_eq!(
            verify_image(&downloads[0], &changed),
            Err(ImageDownloadError::DigestMismatch)
        );
        // An SVG too large to keep as a vector goes straight to its rendering.
        let large = HYPOTENUSE_IMAGES.replace("\"size\":3328", "\"size\":4194305");
        let downloads = parse_image_downloads(&large, &files()).unwrap();
        assert_eq!(downloads[0].expected, None);
        assert!(downloads[0].url.contains("1280px-Hypotenuse.svg.png"));
    }

    fn reply(info: &str) -> String {
        format!(
            "{{\"batchcomplete\":true,\"query\":{{\"pages\":[{{\"ns\":6,\"title\":\"File:A.png\",\"imageinfo\":[{info}]}}]}}}}"
        )
    }

    fn one(info: &str) -> Result<ImageDownload, ImageDownloadError> {
        parse_image_downloads(&reply(info), &["File:A.png".to_owned()]).map(|mut d| d.remove(0))
    }

    #[test]
    fn a_gif_rendering_may_be_larger_than_a_gif_original() {
        // enwiki *Fluorescence*: `File:Fluorescent Coral Movie.gif` is a
        // 600 px, 65,204,502-byte animation; its 500 px rendering is
        // 44,636,174 bytes.
        let info = r#"{"mime":"image/gif","width":600,"size":65204502,"sha1":"abcdefabcdefabcdefabcdefabcdefabcdefabcd",
            "url":"https://upload.wikimedia.org/wikipedia/commons/b/b2/Fluorescent_Coral_Movie.gif",
            "thumburl":"https://thumb.wikimedia.org/wikipedia/commons/thumb/b/b2/Fluorescent_Coral_Movie.gif/500px-Fluorescent_Coral_Movie.gif"}"#;
        let files = ["File:A.png".to_owned()];
        let rendering = parse_image_downloads_at(&reply(info), &files, 500)
            .unwrap()
            .remove(0);
        assert_eq!(rendering.expected, None, "a rendering");
        assert_eq!(rendering.max_bytes(), MAX_GIF_RENDERING_BYTES);
        assert!(rendering.max_bytes() > 44_636_174);
        // An original keeps its own cap, and other renderings theirs.
        let png = info.replace(
            "Movie.gif/500px-Fluorescent_Coral_Movie.gif",
            "Movie.gif/500px-Fluorescent_Coral_Movie.gif.png",
        );
        let png = parse_image_downloads_at(&reply(&png), &files, 500)
            .unwrap()
            .remove(0);
        assert_eq!(png.max_bytes(), MAX_IMAGE_BYTES);
    }

    #[test]
    fn an_original_too_large_to_pack_uses_a_narrower_standard_rendering() {
        let info = |width: u32, size: u64| {
            format!(
                r#"{{"mime":"image/gif","width":{width},"size":{size},"sha1":"abcdefabcdefabcdefabcdefabcdefabcdefabcd",
                   "url":"https://upload.wikimedia.org/wikipedia/commons/b/b9/Mandelbrot_gradient_iterations.gif",
                   "thumburl":"https://upload.wikimedia.org/wikipedia/commons/b/b9/Mandelbrot_gradient_iterations.gif"}}"#
            )
        };
        let files = ["File:A.png".to_owned()];
        // enwiki *Mandelbrot set*: 480 px, 80,704,906 bytes.
        let download = parse_image_downloads_at(&reply(&info(480, 80_704_906)), &files, 500)
            .unwrap()
            .remove(0);
        assert_eq!(
            download.url,
            "https://thumb.wikimedia.org/wikipedia/commons/thumb/b/b9/Mandelbrot_gradient_iterations.gif/330px-Mandelbrot_gradient_iterations.gif"
        );
        assert_eq!(download.expected, None, "a rendering");
        assert!(media_url_allowed(&download.url));
        // At 1280 px a 1000 px original renders at 960.
        let wide = parse_image_downloads_at(&reply(&info(1000, 80_704_906)), &files, 1280)
            .unwrap()
            .remove(0);
        assert!(wide
            .url
            .ends_with("/960px-Mandelbrot_gradient_iterations.gif"));
        // Within the limit, the original itself; narrower than any
        // standard width, still too large.
        let small = parse_image_downloads_at(&reply(&info(480, 1_000_000)), &files, 500)
            .unwrap()
            .remove(0);
        assert!(small.url.starts_with("https://upload.wikimedia.org/"));
        assert_eq!(
            parse_image_downloads_at(&reply(&info(300, 80_704_906)), &files, 500),
            Err(ImageDownloadError::TooLarge)
        );
    }

    #[test]
    fn a_rendering_of_a_small_raster_keeps_its_original_to_fall_back_on() {
        // File:Kseg-en.png: 724 px, 28,097 bytes; Wikimedia's thumbnailer
        // fails on it (HTTP 500, then 429 at every width).
        let info = |mime: &str, name: &str, size: u64| {
            format!(
                r#"{{"mime":"{mime}","width":724,"size":{size},"sha1":"abcdefabcdefabcdefabcdefabcdefabcdefabcd",
                   "url":"https://upload.wikimedia.org/wikipedia/commons/f/fb/{name}",
                   "thumburl":"https://thumb.wikimedia.org/wikipedia/commons/thumb/f/fb/{name}/500px-{name}{ext}"}}"#,
                // A rendering of a TIFF or PDF is a JPEG.
                ext = if name.ends_with(".png") { "" } else { ".jpg" }
            )
        };
        let files = ["File:A.png".to_owned()];
        let rendering = parse_image_downloads_at(
            &reply(&info("image/png", "Kseg-en.png", 28097)),
            &files,
            500,
        )
        .unwrap()
        .remove(0);
        assert!(rendering.url.contains("/500px-"));
        let original = rendering.original_download().unwrap();
        assert_eq!(
            original.url,
            "https://upload.wikimedia.org/wikipedia/commons/f/fb/Kseg-en.png"
        );
        assert_eq!(
            original.expected,
            Some(Original {
                mime: "image/png",
                sha1: "abcdefabcdefabcdefabcdefabcdefabcdefabcd".into(),
                size: 28097
            })
        );
        assert_eq!(original.accept(), "image/png");
        assert!(original.original_download().is_none());
        // A large original, or one that is not a web raster, has none.
        for (mime, name, size) in [
            ("image/png", "Big.png", MAX_ORIGINAL_FALLBACK_BYTES + 1),
            ("image/tiff", "Scan.tif", 28097),
            ("application/pdf", "Table.pdf", 28097),
        ] {
            let rendering = parse_image_downloads_at(&reply(&info(mime, name, size)), &files, 500)
                .unwrap()
                .remove(0);
            assert!(rendering.original_download().is_none(), "{name}");
        }
        // A GIF is packed as a still when large, so a larger GIF original is
        // a fallback too (enwiki File:Spintronics oscillator.gif: 680 px,
        // 2,594,928 bytes; Wikimedia's 500 px rendering failed with HTTP 500).
        let gif = parse_image_downloads_at(
            &reply(&info("image/gif", "Spintronics_oscillator.gif", 2_594_928)),
            &files,
            500,
        )
        .unwrap()
        .remove(0);
        let original = gif.original_download().expect("a GIF original fallback");
        assert_eq!(original.max_bytes(), MAX_GIF_SOURCE_BYTES);
        let too_big = MAX_GIF_SOURCE_BYTES as u64 + 1;
        let gif =
            parse_image_downloads_at(&reply(&info("image/gif", "Huge.gif", too_big)), &files, 500)
                .unwrap()
                .remove(0);
        assert!(gif.original_download().is_none());
    }

    #[test]
    fn a_large_gif_original_downloads_with_a_higher_cap_and_other_large_originals_do_not() {
        // File:120-cell.gif: 254 px wide, 9,099,792 bytes, narrower than any
        // rendering width, so only the original can be packed (as a still).
        let mut bytes = b"GIF89a".to_vec();
        bytes.resize(9_099_792, 0);
        let sha1 = format!("{:x}", Sha1::digest(&bytes));
        let info = format!(
            r#"{{"mime":"image/gif","width":254,"size":9099792,"sha1":"{sha1}",
               "url":"https://upload.wikimedia.org/wikipedia/commons/f/f9/120-cell.gif",
               "thumburl":"https://upload.wikimedia.org/wikipedia/commons/f/f9/120-cell.gif"}}"#
        );
        let files = ["File:A.png".to_owned()];
        let gif = parse_image_downloads_at(&reply(&info), &files, 500)
            .unwrap()
            .remove(0);
        assert_eq!(gif.max_bytes(), MAX_GIF_SOURCE_BYTES);
        assert_eq!(verify_image(&gif, &bytes), Ok("image/gif"));
        let mut over = bytes.clone();
        over.resize(MAX_GIF_SOURCE_BYTES + 1, 0);
        assert_eq!(verify_image(&gif, &over), Err(ImageDownloadError::TooLarge));
        // A GIF above the higher cap, or a PNG above the usual one, is refused.
        let huge = info.replace("9099792", &(MAX_GIF_SOURCE_BYTES as u64 + 1).to_string());
        assert_eq!(
            parse_image_downloads_at(&reply(&huge), &files, 500),
            Err(ImageDownloadError::TooLarge)
        );
        let png = info.replace("image/gif", "image/png");
        assert_eq!(
            parse_image_downloads_at(&reply(&png), &files, 500),
            Err(ImageDownloadError::TooLarge)
        );
        // A GIF's rendering is an animation too (enwiki *Alexander horned
        // sphere*: a 600 px, 14 MB GIF whose 500 px rendering is 10.3 MB),
        // also packed as a still, with a higher cap again; other
        // renderings keep the usual cap.
        let wide = r#"{"mime":"image/gif","width":600,"size":14297871,"sha1":"abcdefabcdefabcdefabcdefabcdefabcdefabcd",
               "url":"https://upload.wikimedia.org/wikipedia/commons/a/ab/A.gif",
               "thumburl":"https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/A.gif/500px-A.gif"}"#;
        let rendering = parse_image_downloads_at(&reply(wide), &files, 500)
            .unwrap()
            .remove(0);
        assert_eq!(rendering.expected, None);
        assert_eq!(rendering.max_bytes(), MAX_GIF_RENDERING_BYTES);
        let mut animation = b"GIF89a".to_vec();
        animation.resize(10_272_546, 0);
        assert_eq!(verify_image(&rendering, &animation), Ok("image/gif"));
        let photo = wide
            .replace(".gif", ".jpg")
            .replace("image/gif", "image/jpeg");
        let photo = parse_image_downloads_at(&reply(&photo), &files, 500)
            .unwrap()
            .remove(0);
        assert_eq!(photo.max_bytes(), MAX_IMAGE_BYTES);
    }

    #[test]
    fn a_reduced_width_packs_a_wider_raster_as_its_rendering() {
        // 1000 px wide: the original at the usual 1280, the rendering at 960.
        let info = r#"{"mime":"image/png","width":1000,"size":5,"sha1":"abcdefabcdefabcdefabcdefabcdefabcdefabcd",
               "url":"https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png",
               "thumburl":"https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/A.png/960px-A.png"}"#;
        let files = ["File:A.png".to_owned()];
        let usual = parse_image_downloads(&reply(info), &files).unwrap();
        assert!(usual[0].expected.is_some());
        let reduced = parse_image_downloads_at(&reply(info), &files, 960).unwrap();
        assert_eq!(reduced[0].expected, None);
        assert!(reduced[0].url.ends_with("/960px-A.png"));
        assert_eq!(reduced[0].accept(), RENDERING_ACCEPT);
        // An image as narrow as the width stays the verified original.
        let narrow = info.replace("\"width\":1000", "\"width\":960");
        assert!(
            parse_image_downloads_at(&reply(&narrow), &files, 960).unwrap()[0]
                .expected
                .is_some()
        );
    }

    #[test]
    fn small_rasters_download_as_the_original_with_its_hash_and_large_ones_as_a_rendering() {
        let small = one(
            r#"{"mime":"image/png","width":400,"size":5,"sha1":"ABCDEFABCDEFABCDEFABCDEFABCDEFABCDEFABCD",
               "url":"https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png?utm_source=x",
               "thumburl":"https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/A.png/1280px-A.png"}"#,
        )
        .unwrap();
        assert_eq!(
            small.url,
            "https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png"
        );
        assert_eq!(
            small.expected,
            Some(Original {
                mime: "image/png",
                sha1: "abcdefabcdefabcdefabcdefabcdefabcdefabcd".into(),
                size: 5
            })
        );
        assert_eq!(
            small.accept(),
            "image/png",
            "an original is never converted"
        );
        let large = one(
            r#"{"mime":"image/jpeg","width":4000,"size":9000000,"sha1":"abcdefabcdefabcdefabcdefabcdefabcdefabcd",
               "url":"https://upload.wikimedia.org/wikipedia/commons/a/ab/A.jpg",
               "thumburl":"https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/A.jpg/1280px-A.jpg"}"#,
        )
        .unwrap();
        assert_eq!(large.expected, None);
        assert!(large.url.contains("/thumb/"));
    }

    #[test]
    fn untrusted_hosts_and_unknown_formats_are_refused() {
        for info in [
            r#"{"mime":"image/svg+xml","width":10,"thumburl":"https://evil.example/wikipedia/commons/thumb/a/ab/A.svg/1280px-A.svg.png"}"#,
            r#"{"mime":"image/svg+xml","width":10,"thumburl":"http://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/A.svg/1280px-A.svg.png"}"#,
            r#"{"mime":"image/svg+xml","width":10,"thumburl":"https://thumb.wikimedia.org/w/index.php"}"#,
            r#"{"mime":"image/svg+xml","width":10,"thumburl":"https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/A.svg/1280px-A.svg"}"#,
            r#"{"mime":"image/svg+xml","width":10}"#,
            r#"{"mime":"image/png","width":10,"size":5,"url":"https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png"}"#,
        ] {
            assert!(
                matches!(one(info), Err(ImageDownloadError::NoUsableUrl(_))),
                "{info}"
            );
        }
        assert!(matches!(
            parse_image_downloads(&reply("{}"), &["File:B.png".to_owned()]),
            Err(ImageDownloadError::Metadata(
                MediaMetadataError::MissingFile(_)
            ))
        ));
    }

    #[test]
    fn downloads_must_match_their_format_size_and_hash() {
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        let original = ImageDownload {
            file_title: "File:A.png".into(),
            url: "https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png".into(),
            expected: Some(Original {
                mime: "image/png",
                sha1: hex(&Sha1::digest(&png)),
                size: png.len() as u64,
            }),
            fallback: None,
            original: None,
        };
        assert_eq!(verify_image(&original, &png), Ok("image/png"));
        let mut changed = png.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert_eq!(
            verify_image(&original, &changed),
            Err(ImageDownloadError::DigestMismatch)
        );
        assert_eq!(
            verify_image(&original, b"<svg onload=alert(1)>"),
            Err(ImageDownloadError::WrongFormat)
        );
        let webp = b"RIFF\x10\0\0\0WEBPVP8 ".to_vec();
        assert_eq!(
            verify_image(&original, &webp),
            Err(ImageDownloadError::WrongFormat),
            "an original converted to another format is refused"
        );
        // A rendering is stored in whichever pack format arrived.
        let rendering = ImageDownload {
            expected: None,
            ..original
        };
        assert_eq!(verify_image(&rendering, &webp), Ok("image/webp"));
        assert_eq!(verify_image(&rendering, &png), Ok("image/png"));
        assert_eq!(
            verify_image(&rendering, &[0xFF, 0xD8, 0xFF, 0xE0]),
            Ok("image/jpeg")
        );
        for refused in [&b"<svg/>"[..], b"<!doctype html>", b"%PDF-1.7", b""] {
            assert_eq!(
                verify_image(&rendering, refused),
                Err(ImageDownloadError::WrongFormat)
            );
        }
        assert_eq!(
            verify_image(&rendering, &vec![0xFF; MAX_IMAGE_BYTES + 1]),
            Err(ImageDownloadError::TooLarge)
        );
    }

    #[test]
    fn article_image_sources_map_to_their_file() {
        assert_eq!(
            media_file_name("//upload.wikimedia.org/wikipedia/commons/thumb/d/d2/Pythagorean.svg/250px-Pythagorean.svg.png"),
            Some("Pythagorean.svg".into())
        );
        assert_eq!(
            media_file_name("https://upload.wikimedia.org/wikipedia/en/e/ed/Caf%C3%A9_(1).jpg"),
            Some("Café_(1).jpg".into())
        );
        assert_eq!(file_title_key("File:Café (1).jpg"), "Café_(1).jpg");
        for src in [
            "//evil.example/wikipedia/commons/a/ab/A.png",
            "http://upload.wikimedia.org/wikipedia/commons/a/ab/A.png",
            "//upload.wikimedia.org/math/render/svg/abc",
            "//upload.wikimedia.org/wikipedia/commons/a/xy/A.png",
            "./A.png",
        ] {
            assert_eq!(media_file_name(src), None, "{src}");
        }
    }

    #[test]
    fn media_urls_are_canonical_only() {
        assert!(media_url_allowed(
            "https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png"
        ));
        for url in [
            "https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png?x=1",
            "https://upload.wikimedia.org:444/wikipedia/commons/a/ab/A.png",
            "https://user@upload.wikimedia.org/wikipedia/commons/a/ab/A.png",
            "https://upload.wikimedia.org/w/api.php",
            "https://en.wikipedia.org/wikipedia/commons/a/ab/A.png",
            "https://upload.wikimedia.org/wikipedia/commons/a/ab/A\".png",
        ] {
            assert!(!media_url_allowed(url), "{url}");
        }
    }
}
