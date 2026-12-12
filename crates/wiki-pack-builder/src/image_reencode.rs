//! PACK-003: shrink a verified image before it goes into a pack, without
//! losing a single pixel of what the reader shows.
//!
//! Owner decision 2026-11-17 ("lossless + still for big GIFs"):
//!
//! * a PNG or a single-frame GIF becomes lossless WebP when that is smaller.
//!   The WebP is decoded again and must give exactly the same RGBA pixels,
//!   so diagram labels are as legible as in the source. A PNG with an
//!   embedded colour profile, gamma or chromaticities other than sRGB's, an
//!   animated PNG, or 16-bit samples is kept as it is, because lossless WebP
//!   could not reproduce it exactly;
//! * an animated GIF larger than [`ANIMATION_STILL_BYTES`] is packed as its
//!   first frame (lossless WebP), and the reader labels it as a still whose
//!   animation is online only. A smaller animation is kept whole;
//! * JPEG and WebP are kept as they are; re-encoding them losslessly would
//!   only grow them.
//!
//! Owner decision 2026-12-09 ("photos only as JPEG"), PACK-005:
//!
//! * a photo-like still (opaque, more than [`PHOTO_MIN_COLOURS`] distinct
//!   colours) stored as PNG or WebP becomes JPEG at [`PHOTO_JPEG_QUALITY`]
//!   when that is smaller, keeping a PNG's colour profile. Diagrams, which
//!   have few colours, and images with transparency stay lossless;
//! * a JPEG is re-compressed at [`PHOTO_JPEG_QUALITY`] when that saves at
//!   least a tenth, keeping its colour profile. A JPEG whose orientation tag
//!   asks for a rotation, or whose profile does not match its colours, is
//!   kept as it is.
//!
//! Anything that cannot be decoded within [`decode_limits`] is kept as the
//! verified original: re-encoding is an optimisation, never a reason to
//! change or drop an image.

use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPEncoder;
use image::metadata::Orientation;
use image::{
    AnimationDecoder, DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits,
};
use wiki_model::MediaDerivation;

/// An animated GIF above this size is packed as a still (owner decision).
pub const ANIMATION_STILL_BYTES: usize = 2 * 1024 * 1024;

/// JPEG quality for photos (owner decision 2026-12-09, from a comparison on
/// `enwiki-physics-01`).
pub const PHOTO_JPEG_QUALITY: u8 = 75;
/// A still with more distinct colours than this is photo-like; diagrams,
/// even shaded ones, have far fewer.
pub const PHOTO_MIN_COLOURS: usize = 8000;

/// Largest decoded image the re-encoder will hold in memory.
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_DIMENSION: u32 = 16_384;

/// The bytes to store in a pack for one verified image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedImage {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    /// `None` when `bytes` are the downloaded file unchanged.
    pub derivation: Option<MediaDerivation>,
}

fn decode_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    limits
}

/// What to store for `bytes`, already verified as `mime`.
pub fn pack_image(bytes: Vec<u8>, mime: &'static str) -> PackedImage {
    let derived = match mime {
        "image/png" => png_colour(&bytes).and_then(|colour| {
            let (image, icc) = decode_png(&bytes)?;
            let photo = is_photo(&image)
                .then(|| jpeg(&image, icc))
                .flatten()
                .filter(|jpeg| jpeg.len() < bytes.len());
            match photo {
                Some(jpeg) => Some((jpeg, MediaDerivation::LossyJpeg)),
                // Lossless WebP is sRGB with 8-bit samples only.
                None if colour == PngColour::Srgb && is_8_bit(&image) => {
                    smaller_lossless(&image, bytes.len())
                        .map(|webp| (webp, MediaDerivation::LosslessWebp))
                }
                None => None,
            }
        }),
        "image/webp" => decode_webp(&bytes)
            .and_then(|image| photo_jpeg(&image))
            .filter(|jpeg| jpeg.len() < bytes.len())
            .map(|jpeg| (jpeg, MediaDerivation::LossyJpeg)),
        "image/jpeg" => recompressed_jpeg(&bytes).map(|jpeg| (jpeg, MediaDerivation::LossyJpeg)),
        "image/gif" => gif(&bytes),
        _ => None,
    };
    match derived {
        Some((derived, derivation)) => PackedImage {
            bytes: derived,
            mime: derivation.stored_mime(),
            derivation: Some(derivation),
        },
        None => PackedImage {
            bytes,
            mime,
            derivation: None,
        },
    }
}

/// How a still PNG defines its colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PngColour {
    /// Its pixels alone, as in lossless WebP (which is sRGB): no colour
    /// profile, and gamma or chromaticity only if they restate sRGB, as
    /// image editors often write.
    Srgb,
    /// An embedded colour profile, which a JPEG can carry too.
    Profile,
}

/// How `bytes`, a PNG, defines its colours; `None` for an animation, a
/// gamma or chromaticity other than sRGB's without a profile, or a broken
/// chunk list.
fn png_colour(bytes: &[u8]) -> Option<PngColour> {
    let (mut profile, mut other) = (false, false);
    let mut at = 8;
    while at + 8 <= bytes.len() {
        let length = u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        let kind = &bytes[at + 4..at + 8];
        let next = (length as usize)
            .checked_add(12)
            .and_then(|step| at.checked_add(step))
            .filter(|next| *next <= bytes.len())?;
        let data = &bytes[at + 8..next - 4];
        match kind {
            b"acTL" => return None,
            b"iCCP" => profile = true,
            b"gAMA" => other |= !values_near(data, &SRGB_GAMMA),
            b"cHRM" => other |= !values_near(data, &SRGB_CHROMATICITIES),
            b"IEND" => {
                // A profile overrides gamma and chromaticity (PNG §11.3.3).
                return match (profile, other) {
                    (true, _) => Some(PngColour::Profile),
                    (false, false) => Some(PngColour::Srgb),
                    (false, true) => None,
                };
            }
            _ => {}
        }
        at = next;
    }
    None
}

/// sRGB's gamma (1/2.2) and chromaticities (white point, red, green,
/// blue), in units of 1/100000, as the PNG specification gives them.
const SRGB_GAMMA: [u32; 1] = [45_455];
const SRGB_CHROMATICITIES: [u32; 8] = [
    31_270, 32_900, 64_000, 33_000, 30_000, 60_000, 15_000, 6_000,
];

/// `data` is big-endian `u32`s each within rounding (±2) of `expected`.
fn values_near(data: &[u8], expected: &[u32]) -> bool {
    data.len() == expected.len() * 4
        && data.chunks_exact(4).zip(expected).all(|(raw, want)| {
            u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]).abs_diff(*want) <= 2
        })
}

/// Whether `bytes` decode as a PNG, within the decoding limits.
pub(crate) fn png_decodes(bytes: &[u8]) -> bool {
    decode_png(bytes).is_some()
}

/// A PNG's pixels and colour profile.
fn decode_png(bytes: &[u8]) -> Option<(DynamicImage, Option<Vec<u8>>)> {
    let mut decoder = PngDecoder::with_limits(Cursor::new(bytes), decode_limits()).ok()?;
    let icc = decoder.icc_profile().ok()?;
    Some((DynamicImage::from_decoder(decoder).ok()?, icc))
}

fn is_8_bit(image: &DynamicImage) -> bool {
    matches!(
        image,
        DynamicImage::ImageLuma8(_)
            | DynamicImage::ImageLumaA8(_)
            | DynamicImage::ImageRgb8(_)
            | DynamicImage::ImageRgba8(_)
    )
}

/// A still WebP, decoded; an animation is kept as it is.
fn decode_webp(bytes: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::WebP);
    reader.limits(decode_limits());
    reader.decode().ok()
}

/// Whether `image` is a photo: fully opaque, with more than
/// [`PHOTO_MIN_COLOURS`] distinct colours.
fn is_photo(image: &DynamicImage) -> bool {
    let rgba = image.to_rgba8();
    if rgba.pixels().any(|pixel| pixel.0[3] != 255) {
        return false;
    }
    let mut colours = std::collections::HashSet::new();
    rgba.pixels().any(|pixel| {
        colours.insert([pixel.0[0], pixel.0[1], pixel.0[2]]);
        colours.len() > PHOTO_MIN_COLOURS
    })
}

/// A photo-like `image` as JPEG.
fn photo_jpeg(image: &DynamicImage) -> Option<Vec<u8>> {
    is_photo(image).then(|| jpeg(image, None)).flatten()
}

/// `image` (8-bit grey or RGB) as JPEG at [`PHOTO_JPEG_QUALITY`], with
/// `icc` embedded, checked to decode to the same size.
fn jpeg(image: &DynamicImage, icc: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let (image, space) = match image {
        DynamicImage::ImageLuma8(_) => (image.clone(), b"GRAY"),
        DynamicImage::ImageRgb8(_) => (image.clone(), b"RGB "),
        grey if !grey.color().has_color() => (DynamicImage::ImageLuma8(grey.to_luma8()), b"GRAY"),
        other => (DynamicImage::ImageRgb8(other.to_rgb8()), b"RGB "),
    };
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, PHOTO_JPEG_QUALITY);
    if let Some(icc) = icc {
        // A profile for another colour model (CMYK) cannot describe these
        // pixels.
        if icc.get(16..20) != Some(space.as_slice()) {
            return None;
        }
        encoder.set_icc_profile(icc).ok()?;
    }
    encoder
        .write_image(
            image.as_bytes(),
            image.width(),
            image.height(),
            image.color().into(),
        )
        .ok()?;
    let mut reader = ImageReader::with_format(Cursor::new(&out), ImageFormat::Jpeg);
    reader.limits(decode_limits());
    let back = reader.decode().ok()?;
    (back.width() == image.width() && back.height() == image.height()).then_some(out)
}

/// A JPEG re-compressed at [`PHOTO_JPEG_QUALITY`], if that saves at least
/// a tenth. Its colour profile is carried over; a profile for another
/// colour model than the decoded pixels' (CMYK), a rotation, or a file
/// that does not end where a JPEG ends keeps the original.
fn recompressed_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    // The decoder fills a cut-off file with grey; only a complete one, ending
    // with its end-of-image marker, is re-encoded.
    if !bytes.ends_with(&[0xFF, 0xD9]) {
        return None;
    }
    let mut decoder = JpegDecoder::new(Cursor::new(bytes)).ok()?;
    decoder.set_limits(decode_limits()).ok()?;
    if decoder.orientation().ok()? != Orientation::NoTransforms {
        return None;
    }
    let icc = decoder.icc_profile().ok()?;
    let image = DynamicImage::from_decoder(decoder).ok()?;
    if !matches!(
        image,
        DynamicImage::ImageLuma8(_) | DynamicImage::ImageRgb8(_)
    ) {
        return None;
    }
    jpeg(&image, icc).filter(|jpeg| jpeg.len() * 10 <= bytes.len() * 9)
}

/// `image` as lossless WebP, if that is smaller than `original_len` and
/// decodes back to exactly the same pixels.
fn smaller_lossless(image: &DynamicImage, original_len: usize) -> Option<Vec<u8>> {
    lossless_webp(image).filter(|webp| webp.len() < original_len)
}

fn lossless_webp(image: &DynamicImage) -> Option<Vec<u8>> {
    let mut webp = Vec::new();
    image
        .write_with_encoder(WebPEncoder::new_lossless(&mut webp))
        .ok()?;
    let mut reader = ImageReader::with_format(Cursor::new(&webp), ImageFormat::WebP);
    reader.limits(decode_limits());
    let back = reader.decode().ok()?;
    (back.to_rgba8() == image.to_rgba8()).then_some(webp)
}

/// A single-frame GIF as smaller lossless WebP, or a large animation as
/// its first frame.
fn gif(bytes: &[u8]) -> Option<(Vec<u8>, MediaDerivation)> {
    let mut decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
    decoder.set_limits(decode_limits()).ok()?;
    let mut frames = decoder.into_frames();
    // Each frame is the whole canvas as shown at that point.
    let first = DynamicImage::ImageRgba8(frames.next()?.ok()?.into_buffer());
    let animated = frames.next().is_some();
    if !animated {
        return smaller_lossless(&first, bytes.len())
            .map(|webp| (webp, MediaDerivation::LosslessWebp));
    }
    if bytes.len() <= ANIMATION_STILL_BYTES {
        return None;
    }
    lossless_webp(&first).map(|webp| (webp, MediaDerivation::FirstFrameStill))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::codecs::png::PngEncoder;
    use image::{Delay, Frame, ImageEncoder, Rgba, RgbaImage};

    /// A diagram-like image: flat colours and a thin "label" line, which
    /// lossless WebP stores far smaller than PNG does.
    fn diagram(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| {
            if y == height / 2 || x % 50 == 0 {
                Rgba([0, 0, 0, 255])
            } else if x < width / 2 {
                Rgba([200, 30, 30, 255])
            } else {
                Rgba([255, 255, 255, 0])
            }
        })
    }

    fn png(image: &RgbaImage) -> Vec<u8> {
        let mut out = Vec::new();
        PngEncoder::new(&mut out)
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        out
    }

    /// Insert a chunk before IDAT.
    fn with_chunk(png: &[u8], kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = png[..33].to_vec();
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc = crc32fast::Hasher::new();
        crc.update(kind);
        crc.update(data);
        out.extend_from_slice(&crc.finalize().to_be_bytes());
        out.extend_from_slice(&png[33..]);
        out
    }

    fn gif_with(frames: &[RgbaImage]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = GifEncoder::new_with_speed(&mut out, 30);
            encoder.set_repeat(Repeat::Infinite).unwrap();
            for frame in frames {
                encoder
                    .encode_frame(Frame::from_parts(
                        frame.clone(),
                        0,
                        0,
                        Delay::from_numer_denom_ms(100, 1),
                    ))
                    .unwrap();
            }
        }
        out
    }

    fn decoded(bytes: &[u8]) -> RgbaImage {
        image::load_from_memory(bytes).unwrap().to_rgba8()
    }

    /// The first frame as the reader shows it: the whole canvas.
    fn first_gif_frame(bytes: &[u8]) -> RgbaImage {
        let decoder = GifDecoder::new(Cursor::new(bytes)).unwrap();
        decoder.into_frames().next().unwrap().unwrap().into_buffer()
    }

    /// A photo-like image: smooth gradients with fine texture, tens of
    /// thousands of colours, fully opaque.
    fn photo(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| {
            let texture = ((x * 7 + y * 13) % 11) as u8;
            Rgba([
                (x * 255 / width) as u8 ^ texture,
                (y * 255 / height) as u8,
                ((x + y) % 256) as u8 / 2 + texture,
                255,
            ])
        })
    }

    fn jpeg_of(image: &RgbaImage, quality: u8, icc: Option<Vec<u8>>) -> Vec<u8> {
        let rgb = DynamicImage::ImageRgba8(image.clone()).to_rgb8();
        let mut out = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
        if let Some(icc) = icc {
            encoder.set_icc_profile(icc).unwrap();
        }
        encoder
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .unwrap();
        out
    }

    /// A stand-in colour profile: a 128-byte header naming `space`.
    fn icc(space: &[u8; 4]) -> Vec<u8> {
        let mut profile = vec![0u8; 128];
        profile[..4].copy_from_slice(&128u32.to_be_bytes());
        profile[16..20].copy_from_slice(space);
        profile[36..40].copy_from_slice(b"acsp");
        profile
    }

    fn icc_of(jpeg: &[u8]) -> Option<Vec<u8>> {
        JpegDecoder::new(Cursor::new(jpeg))
            .unwrap()
            .icc_profile()
            .unwrap()
    }

    #[test]
    fn a_photo_png_becomes_jpeg_and_a_diagram_or_transparent_one_stays_lossless() {
        let source = photo(400, 300);
        let original = png(&source);
        let packed = pack_image(original.clone(), "image/png");
        assert_eq!(packed.mime, "image/jpeg");
        assert_eq!(packed.derivation, Some(MediaDerivation::LossyJpeg));
        assert!(packed.bytes.len() * 4 < original.len());
        let back = decoded(&packed.bytes);
        assert_eq!(back.dimensions(), source.dimensions());

        // The same photo with one see-through pixel keeps its transparency.
        let mut clear = source.clone();
        clear.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
        let packed = pack_image(png(&clear), "image/png");
        assert_eq!(packed.derivation, Some(MediaDerivation::LosslessWebp));
        assert_eq!(decoded(&packed.bytes), clear);

        // A diagram, however large, has too few colours to count as a photo.
        let mut shaded = diagram(400, 300);
        for (x, y, pixel) in shaded.enumerate_pixels_mut() {
            if x < 100 && y < 70 {
                *pixel = Rgba([(x * 2) as u8, (y * 3) as u8, 90, 255]);
            }
        }
        assert!(!is_photo(&DynamicImage::ImageRgba8(shaded.clone())));
        let packed = pack_image(png(&shaded), "image/png");
        assert_eq!(packed.derivation, Some(MediaDerivation::LosslessWebp));
        assert_eq!(decoded(&packed.bytes), shaded);
    }

    #[test]
    fn a_photo_png_with_a_colour_profile_becomes_jpeg_with_that_profile() {
        let profile = icc(b"RGB ");
        let mut compressed = Vec::new();
        {
            use std::io::Write;
            let mut z = flate2::write::ZlibEncoder::new(&mut compressed, Default::default());
            z.write_all(&profile).unwrap();
        }
        let mut iccp = b"Display P3\0\0".to_vec();
        iccp.extend_from_slice(&compressed);
        let original = with_chunk(&png(&photo(400, 300)), b"iCCP", &iccp);
        let packed = pack_image(original.clone(), "image/png");
        assert_eq!(packed.derivation, Some(MediaDerivation::LossyJpeg));
        assert_eq!(icc_of(&packed.bytes), Some(profile));

        // A profile for another colour model keeps the PNG as it is.
        let mut compressed = Vec::new();
        {
            use std::io::Write;
            let mut z = flate2::write::ZlibEncoder::new(&mut compressed, Default::default());
            z.write_all(&icc(b"CMYK")).unwrap();
        }
        let mut iccp = b"Odd\0\0".to_vec();
        iccp.extend_from_slice(&compressed);
        let odd = with_chunk(&png(&photo(400, 300)), b"iCCP", &iccp);
        assert_eq!(pack_image(odd.clone(), "image/png").bytes, odd);
    }

    #[test]
    fn a_photo_webp_becomes_jpeg_and_a_diagram_webp_is_kept() {
        let webp = lossless_webp(&DynamicImage::ImageRgba8(photo(400, 300))).unwrap();
        let packed = pack_image(webp.clone(), "image/webp");
        assert_eq!(packed.mime, "image/jpeg");
        assert_eq!(packed.derivation, Some(MediaDerivation::LossyJpeg));
        assert!(packed.bytes.len() < webp.len());

        let diagram = lossless_webp(&DynamicImage::ImageRgba8(diagram(400, 300))).unwrap();
        let packed = pack_image(diagram.clone(), "image/webp");
        assert_eq!(packed.derivation, None);
        assert_eq!(packed.bytes, diagram);
    }

    #[test]
    fn a_jpeg_is_recompressed_with_its_colour_profile_when_that_saves_a_tenth() {
        let source = photo(400, 300);
        let profile = icc(b"RGB ");
        let fine = jpeg_of(&source, 98, Some(profile.clone()));
        let packed = pack_image(fine.clone(), "image/jpeg");
        assert_eq!(packed.mime, "image/jpeg");
        assert_eq!(packed.derivation, Some(MediaDerivation::LossyJpeg));
        assert!(packed.bytes.len() * 10 <= fine.len() * 9);
        assert_eq!(icc_of(&packed.bytes), Some(profile));
        assert_eq!(decoded(&packed.bytes).dimensions(), source.dimensions());

        // Already at this quality: re-compressing would save too little.
        let plain = jpeg_of(&source, PHOTO_JPEG_QUALITY, None);
        let packed = pack_image(plain.clone(), "image/jpeg");
        assert_eq!(packed.derivation, None);
        assert_eq!(packed.bytes, plain);

        // A profile for another colour model than the pixels is not trusted.
        let cmyk = jpeg_of(&source, 98, Some(icc(b"CMYK")));
        assert_eq!(pack_image(cmyk.clone(), "image/jpeg").bytes, cmyk);

        // Undecodable bytes are kept as verified.
        let truncated = fine[..fine.len() / 3].to_vec();
        assert_eq!(pack_image(truncated.clone(), "image/jpeg").bytes, truncated);
    }

    #[test]
    fn a_jpeg_tagged_to_be_rotated_is_kept() {
        let fine = jpeg_of(&photo(400, 300), 98, None);
        // An Exif APP1 segment, big-endian TIFF, one IFD entry: Orientation
        // (0x0112), SHORT, count 1, value 6 (rotate 90° clockwise).
        let mut exif =
            b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0".to_vec();
        let mut app1 = vec![0xFF, 0xE1];
        app1.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
        app1.append(&mut exif);
        let mut rotated = fine[..2].to_vec();
        rotated.extend_from_slice(&app1);
        rotated.extend_from_slice(&fine[2..]);
        let mut decoder = JpegDecoder::new(Cursor::new(&rotated)).unwrap();
        assert_eq!(decoder.orientation().unwrap(), Orientation::Rotate90);
        let packed = pack_image(rotated.clone(), "image/jpeg");
        assert_eq!(packed.derivation, None);
        assert_eq!(packed.bytes, rotated);
    }

    #[test]
    fn a_png_becomes_smaller_lossless_webp_with_identical_pixels() {
        let source = diagram(400, 300);
        let original = png(&source);
        let packed = pack_image(original.clone(), "image/png");
        assert_eq!(packed.mime, "image/webp");
        assert_eq!(packed.derivation, Some(MediaDerivation::LosslessWebp));
        assert!(packed.bytes.len() < original.len());
        assert_eq!(decoded(&packed.bytes), source);
    }

    #[test]
    fn a_png_lossless_webp_cannot_shrink_is_kept() {
        // Noise: neither format compresses it, and WebP has more overhead.
        let mut seed = 7u32;
        let noise = RgbaImage::from_fn(64, 64, |_, _| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let [a, b, c, d] = seed.to_be_bytes();
            Rgba([a, b, c, d])
        });
        let original = png(&noise);
        let packed = pack_image(original.clone(), "image/png");
        if packed.derivation.is_none() {
            assert_eq!(packed.bytes, original);
            assert_eq!(packed.mime, "image/png");
        } else {
            assert!(packed.bytes.len() < original.len());
            assert_eq!(decoded(&packed.bytes), noise);
        }
    }

    #[test]
    fn png_colour_management_and_animation_are_never_re_encoded() {
        let original = png(&diagram(400, 300));
        let be =
            |values: &[u32]| -> Vec<u8> { values.iter().flat_map(|v| v.to_be_bytes()).collect() };
        let kept: [(&[u8; 4], Vec<u8>); 4] = [
            (b"iCCP", b"sRGB\0\0profile".to_vec()),
            (b"acTL", be(&[2, 0])),
            (b"gAMA", be(&[100_000])),
            (
                b"cHRM",
                be(&[
                    31_270, 32_900, 64_000, 33_000, 30_000, 60_000, 15_000, 9_000,
                ]),
            ),
        ];
        for (kind, data) in kept {
            let marked = with_chunk(&original, kind, &data);
            let packed = pack_image(marked.clone(), "image/png");
            assert_eq!(packed.derivation, None, "{}", String::from_utf8_lossy(kind));
            assert_eq!(packed.bytes, marked);
        }
        // Gamma and chromaticities that restate sRGB (as the real Nile basin
        // map's do) change nothing that WebP would show differently.
        let srgb = with_chunk(
            &with_chunk(&original, b"gAMA", &be(&[45_454])),
            b"cHRM",
            &be(&[
                31_270, 32_900, 64_000, 33_000, 30_000, 60_000, 15_000, 6_000,
            ]),
        );
        assert_eq!(
            pack_image(srgb, "image/png").derivation,
            Some(MediaDerivation::LosslessWebp)
        );
        // A chunk running past the end of the file is not plain.
        let mut overlong = with_chunk(&original, b"tEXt", b"x");
        overlong[33..37].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(pack_image(overlong.clone(), "image/png").bytes, overlong);
        // An undecodable or truncated PNG is kept as verified.
        let truncated = original[..original.len() / 2].to_vec();
        assert_eq!(pack_image(truncated.clone(), "image/png").bytes, truncated);
    }

    #[test]
    fn a_still_gif_becomes_lossless_webp() {
        let source = diagram(300, 200);
        let original = gif_with(std::slice::from_ref(&source));
        let packed = pack_image(original.clone(), "image/gif");
        assert_eq!(packed.derivation, Some(MediaDerivation::LosslessWebp));
        assert!(packed.bytes.len() < original.len());
        assert_eq!(decoded(&packed.bytes), first_gif_frame(&original));
    }

    #[test]
    fn a_small_animation_is_kept_whole() {
        let original = gif_with(&[diagram(120, 80), diagram(80, 80).clone(), diagram(120, 80)]);
        assert!(original.len() <= ANIMATION_STILL_BYTES);
        let packed = pack_image(original.clone(), "image/gif");
        assert_eq!(packed.derivation, None);
        assert_eq!(packed.bytes, original);
        assert_eq!(packed.mime, "image/gif");
    }

    #[test]
    fn a_large_animation_is_packed_as_its_first_frame() {
        // Frames of noise make a GIF above the still threshold quickly.
        let mut seed = 1u32;
        let mut frame = || {
            RgbaImage::from_fn(480, 270, |_, _| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let v = (seed >> 24) as u8;
                Rgba([v, v / 2, 255 - v, 255])
            })
        };
        let frames: Vec<RgbaImage> = (0..24).map(|_| frame()).collect();
        let original = gif_with(&frames);
        assert!(original.len() > ANIMATION_STILL_BYTES, "{}", original.len());
        let first_shown = first_gif_frame(&original);
        let packed = pack_image(original.clone(), "image/gif");
        assert_eq!(packed.mime, "image/webp");
        assert_eq!(packed.derivation, Some(MediaDerivation::FirstFrameStill));
        assert_eq!(decoded(&packed.bytes), first_shown);
        assert!(packed.bytes.len() < original.len() / 10);
    }

    #[test]
    fn jpeg_and_webp_are_kept_as_they_are() {
        for mime in ["image/jpeg", "image/webp"] {
            let bytes = b"verified elsewhere".to_vec();
            let packed = pack_image(bytes.clone(), mime);
            assert_eq!(
                (packed.bytes, packed.mime, packed.derivation),
                (bytes, mime, None)
            );
        }
    }
}
