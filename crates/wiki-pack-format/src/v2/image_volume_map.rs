//! Which of an article pack's image volumes holds each image it uses
//! (REM-014; owner decision 3 of 2026-12-18).
//!
//! An optional article-pack object, [`IMAGE_VOLUME_MAP`]. Without it a
//! reader knows only the pack's volumes as a whole; with it, an app can
//! name the exact volume an article's missing image is in. Packs written
//! before it existed simply lack it.
//!
//! Encoding: entries of [`ENTRY_BYTES`] bytes, the image's SHA-256 (32
//! bytes) then a big-endian `u16` index into the manifest's
//! `image_volumes`, in strictly increasing digest order (so each image
//! appears once and the bytes are canonical).

use super::manifest::MAX_IMAGE_VOLUMES;

/// The object path of an article pack's image-to-volume map.
pub const IMAGE_VOLUME_MAP: &str = "image-volumes.bin";
/// Bytes per entry: a SHA-256 and a `u16` volume index.
pub const ENTRY_BYTES: usize = 34;
/// Bound on entries: far more images than an article pack's articles use.
pub const MAX_ENTRIES: usize = 1_000_000;
/// Bound on the object's size.
pub const MAX_MAP_BYTES: u64 = (ENTRY_BYTES * MAX_ENTRIES) as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageVolumeMapError {
    /// Empty, not a whole number of entries, or over [`MAX_MAP_BYTES`].
    Size,
    /// Digests not in strictly increasing order (or repeated).
    Order,
    /// A volume index not below the manifest's number of volumes.
    Volume,
}

/// Encode `entries` (image SHA-256, index into `image_volumes`). They are
/// sorted here; a repeated digest or an index past `volumes` is an error.
pub fn encode(
    entries: &mut [([u8; 32], u16)],
    volumes: usize,
) -> Result<Vec<u8>, ImageVolumeMapError> {
    entries.sort_unstable_by_key(|(sha, _)| *sha);
    let mut bytes = Vec::with_capacity(entries.len() * ENTRY_BYTES);
    for (sha, volume) in entries.iter() {
        bytes.extend_from_slice(sha);
        bytes.extend_from_slice(&volume.to_be_bytes());
    }
    decode(&bytes, volumes)?;
    Ok(bytes)
}

/// Decode and check a map for a pack naming `volumes` image volumes.
pub fn decode(bytes: &[u8], volumes: usize) -> Result<Vec<([u8; 32], u16)>, ImageVolumeMapError> {
    if bytes.is_empty() || bytes.len() % ENTRY_BYTES != 0 || bytes.len() as u64 > MAX_MAP_BYTES {
        return Err(ImageVolumeMapError::Size);
    }
    let volumes = volumes.min(MAX_IMAGE_VOLUMES);
    let mut entries = Vec::with_capacity(bytes.len() / ENTRY_BYTES);
    let mut previous: Option<[u8; 32]> = None;
    for entry in bytes.chunks_exact(ENTRY_BYTES) {
        let sha: [u8; 32] = entry[..32].try_into().expect("32 bytes");
        let volume = u16::from_be_bytes([entry[32], entry[33]]);
        if previous.is_some_and(|p| p >= sha) {
            return Err(ImageVolumeMapError::Order);
        }
        if usize::from(volume) >= volumes {
            return Err(ImageVolumeMapError::Volume);
        }
        previous = Some(sha);
        entries.push((sha, volume));
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(n: u8) -> [u8; 32] {
        [n; 32]
    }

    #[test]
    fn entries_round_trip_sorted_and_canonical() {
        let mut entries = vec![(sha(9), 1), (sha(2), 0), (sha(5), 1)];
        let bytes = encode(&mut entries, 2).unwrap();
        assert_eq!(bytes.len(), 3 * ENTRY_BYTES);
        assert_eq!(
            decode(&bytes, 2).unwrap(),
            vec![(sha(2), 0), (sha(5), 1), (sha(9), 1)]
        );
        let mut reordered = vec![(sha(5), 1), (sha(9), 1), (sha(2), 0)];
        assert_eq!(encode(&mut reordered, 2).unwrap(), bytes);
    }

    #[test]
    fn a_bad_size_order_or_volume_is_refused() {
        let bytes = encode(&mut [(sha(1), 0), (sha(2), 1)], 2).unwrap();
        assert_eq!(decode(&[], 2), Err(ImageVolumeMapError::Size));
        assert_eq!(
            decode(&bytes[..ENTRY_BYTES + 1], 2),
            Err(ImageVolumeMapError::Size)
        );
        // Swapped entries: out of order.
        let mut swapped = bytes[ENTRY_BYTES..].to_vec();
        swapped.extend_from_slice(&bytes[..ENTRY_BYTES]);
        assert_eq!(decode(&swapped, 2), Err(ImageVolumeMapError::Order));
        // The same image twice.
        let mut twice = bytes[..ENTRY_BYTES].to_vec();
        twice.extend_from_slice(&bytes[..ENTRY_BYTES]);
        assert_eq!(decode(&twice, 2), Err(ImageVolumeMapError::Order));
        // Index 1 with only one volume.
        assert_eq!(decode(&bytes, 1), Err(ImageVolumeMapError::Volume));
        assert_eq!(
            encode(&mut [(sha(1), 0), (sha(1), 0)], 1),
            Err(ImageVolumeMapError::Order)
        );
    }
}
