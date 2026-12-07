# MOBPACK-002: a JPEG with a large colour profile refused a whole pack (2026-12-07)

## The gap

To time cross-pack search (`MOBPACK_002_CROSS_PACK_SEARCH_2026-12-07.md`), all 69 maths packs were installed into a scratch library on the build computer, with the same installer the phone uses. Packs 01–09 installed. **Pack 10 was refused** with `MediaInvalid`: `Media(SpoofedImage("bfc4d4ca…"))`. The phone would refuse it the same way.

**The cause:** the image is a valid 500×297 CMYK JPEG of 1,860,360 bytes. Most of it is an ICC colour profile in 28 `APP2` segments, so the frame header (`SOF0`) starts at byte 1,829,845. The installer checks that a JPEG really is one with a sane pixel count by walking its markers to the frame header, but it searched only the first 1 MiB (`JPEG_HEAD_BYTES`). It found no frame, called the image spoofed, and refused the pack.

A scan of every JPEG over 1 MiB in the 69 packs found two such images: one in pack 10 and one in pack 11 (`69b81fd0…`, frame header at 1,829,791).

The build's own checks did not catch it: the driver verified each pack's container, not the installer's media rules.

## The fix

`JPEG_HEAD_BYTES` is now `MAX_PACK_IMAGE_BYTES` (8 MiB), the largest image a pack may hold. So the marker walk covers the whole image, and it is still bounded by that size, never by the sizes the segments claim. Nothing else changes: the frame header must still be found before the scan data, and a frame claiming more than 64 megapixels is still refused.

**Regression test:** `jpeg_and_webp_dimensions_are_read_and_capped` (`wiki-store`, extended) builds a file with 28 64 KiB `APP2` segments before the frame header.
- The file is accepted through the same `raster_file_is` check the installer runs.
- With a bomb's 65,535×65,535 frame header instead, it is still refused.
- The test fails without the fix.

**Owner impact:** packs 10 and 11 on the A54 cannot be installed until the app is updated with this fix.
