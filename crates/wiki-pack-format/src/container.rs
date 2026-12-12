//! Deterministic, stream-verified .wpack framing (ADR 0007, accepted).
//!
//! Format: eight-byte magic, big-endian u32 canonical manifest-transcript
//! length, transcript, then raw object bytes in canonical path order.
//! This is an unsigned transport envelope, NOT an installer, signature,
//! official publisher attestation, or proof that required media is present.
//! Callers must stage output and discard it on any error.

use std::io::{self, Read, Write};

use sha2::{Digest, Sha256};

use crate::manifest::{
    Counts, IndexEntry, IndexRole, License, Manifest, ManifestError, Object, Origin, PackMetadata,
    SourceKind, SourceSnapshot, MAX_PACK_INDEXES, MAX_PACK_OBJECTS, TRANSCRIPT_PREFIX,
};

const MAGIC: &[u8; 8] = b"FWPACK01";
/// Bound manifest memory independently of object payload sizes.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug)]
pub enum ContainerError {
    Io(io::Error),
    Manifest(ManifestError),
    InvalidHeader,
    InvalidTranscript,
    ResourceBudget,
    ObjectLength(String),
    ObjectDigest(String),
    TrailingBytes,
    UnsafeStagingPath,
    /// UPD-004: a `.wpack` of another format version: `newer` when a later
    /// app made it (update the app), otherwise an older format this app no
    /// longer reads. Never reported as damage.
    UnsupportedFormat {
        newer: bool,
    },
}

impl From<io::Error> for ContainerError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ManifestError> for ContainerError {
    fn from(error: ManifestError) -> Self {
        Self::Manifest(error)
    }
}

fn read_u32<R: Read>(input: &mut R) -> Result<u32, ContainerError> {
    let mut bytes = [0; 4];
    input.read_exact(&mut bytes)?;
    Ok(u32::from_be_bytes(bytes))
}

fn read_u64<R: Read>(input: &mut R) -> Result<u64, ContainerError> {
    let mut bytes = [0; 8];
    input.read_exact(&mut bytes)?;
    Ok(u64::from_be_bytes(bytes))
}

fn read_field<R: Read>(input: &mut R) -> Result<String, ContainerError> {
    let length = read_u64(input)?;
    if length > 4096 {
        return Err(ContainerError::ResourceBudget);
    }
    let mut bytes = vec![0; length as usize];
    input.read_exact(&mut bytes)?;
    String::from_utf8(bytes).map_err(|_| ContainerError::InvalidTranscript)
}

/// The framing generation a `FWPACKnn` magic names (`FWPACK01` is 1).
fn framing_version(magic: &[u8; 8]) -> Option<u32> {
    let digits = magic.strip_prefix(b"FWPACK")?;
    digits
        .iter()
        .all(u8::is_ascii_digit)
        .then(|| u32::from(digits[0] - b'0') * 10 + u32::from(digits[1] - b'0'))
}

fn check_magic(magic: &[u8; 8]) -> Result<(), ContainerError> {
    if magic == MAGIC {
        return Ok(());
    }
    match framing_version(magic) {
        Some(found) => Err(ContainerError::UnsupportedFormat { newer: found > 1 }),
        None => Err(ContainerError::InvalidHeader),
    }
}

/// The version a `foundation-wikipedia/manifest-identity/v<N>\0` transcript
/// prefix names, if the bytes start with one.
fn transcript_version(bytes: &[u8]) -> Option<u32> {
    let rest = bytes.strip_prefix(b"foundation-wikipedia/manifest-identity/v".as_slice())?;
    let end = rest.iter().take(10).position(|b| *b == 0)?;
    let digits = std::str::from_utf8(&rest[..end]).ok()?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn unsupported(version: u32) -> ContainerError {
    ContainerError::UnsupportedFormat {
        newer: version > crate::manifest::FORMAT_VERSION,
    }
}

fn parse_transcript(bytes: &[u8]) -> Result<Manifest, ContainerError> {
    if !bytes.starts_with(TRANSCRIPT_PREFIX) {
        return Err(match transcript_version(bytes) {
            Some(version) if version != crate::manifest::FORMAT_VERSION => unsupported(version),
            _ => ContainerError::InvalidTranscript,
        });
    }
    let mut input = io::Cursor::new(bytes);
    let mut prefix = vec![0; TRANSCRIPT_PREFIX.len()];
    input.read_exact(&mut prefix)?;
    let version = read_u32(&mut input)?;
    if version != crate::manifest::FORMAT_VERSION {
        return Err(unsupported(version));
    }
    let pack_id = read_field(&mut input)?;
    let project = read_field(&mut input)?;
    let snapshot = read_field(&mut input)?;
    let mut kind = [0];
    input.read_exact(&mut kind)?;
    let origin = match kind[0] {
        1 => Origin::Official {
            publisher: read_field(&mut input)?,
        },
        2 => Origin::Custom {
            definition_id: read_field(&mut input)?,
        },
        _ => return Err(ContainerError::InvalidTranscript),
    };
    let metadata = parse_metadata(&mut input)?;
    let count = read_u64(&mut input)?;
    if count == 0 || count > MAX_PACK_OBJECTS as u64 {
        return Err(ContainerError::ResourceBudget);
    }
    let mut objects = Vec::new();
    for _ in 0..count {
        objects.push(Object {
            path: read_field(&mut input)?,
            sha256: read_field(&mut input)?,
            bytes: read_u64(&mut input)?,
        });
    }
    if input.position() != bytes.len() as u64 {
        return Err(ContainerError::InvalidTranscript);
    }
    let manifest = Manifest {
        version,
        pack_id,
        project,
        snapshot,
        origin,
        metadata,
        objects,
    };
    // Reject noncanonical object order, digest casing, or alternate encodings.
    if manifest.identity_transcript()? != bytes {
        return Err(ContainerError::InvalidTranscript);
    }
    Ok(manifest)
}

fn read_tag<R: Read>(input: &mut R) -> Result<u8, ContainerError> {
    let mut tag = [0];
    input.read_exact(&mut tag)?;
    Ok(tag[0])
}

fn parse_metadata<R: Read>(input: &mut R) -> Result<PackMetadata, ContainerError> {
    let kind = SourceKind::from_tag(read_tag(input)?).ok_or(ContainerError::InvalidTranscript)?;
    let source = SourceSnapshot {
        kind,
        snapshot_id: read_field(input)?,
        manifest_sha256: read_field(input)?,
    };
    let definition_sha256 = read_field(input)?;
    let text_spdx = read_field(input)?;
    let attribution_object = match read_tag(input)? {
        0 => None,
        1 => Some(read_field(input)?),
        _ => return Err(ContainerError::InvalidTranscript),
    };
    let index_count = read_u64(input)?;
    if index_count > MAX_PACK_INDEXES as u64 {
        return Err(ContainerError::ResourceBudget);
    }
    let mut indexes = Vec::new();
    for _ in 0..index_count {
        let path = read_field(input)?;
        let role =
            IndexRole::from_tag(read_tag(input)?).ok_or(ContainerError::InvalidTranscript)?;
        indexes.push(IndexEntry {
            path,
            role,
            schema: read_u32(input)?,
        });
    }
    let counts = Counts {
        articles: read_u64(input)?,
        redirects: read_u64(input)?,
        media: read_u64(input)?,
    };
    Ok(PackMetadata {
        source,
        definition_sha256,
        license: License {
            text_spdx,
            attribution_object,
        },
        indexes,
        counts,
    })
}

pub(crate) fn canonical_objects(manifest: &Manifest) -> Vec<&Object> {
    let mut objects: Vec<_> = manifest.objects.iter().collect();
    objects.sort_by(|a, b| a.path.cmp(&b.path));
    objects
}

struct HashingWriter<'a, W> {
    output: &'a mut W,
    remaining: u64,
    digest: Sha256,
}

impl<W: Write> Write for HashingWriter<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "object exceeds declared length",
            ));
        }
        let written = self.output.write(bytes)?;
        self.remaining -= written as u64;
        self.digest.update(&bytes[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

/// Write a canonical envelope using a bounded streaming producer per object.
/// A failed producer leaves a partial envelope: publish only after Ok.
pub fn write_container<W: Write, F>(
    output: &mut W,
    manifest: &Manifest,
    mut produce: F,
) -> Result<(), ContainerError>
where
    F: FnMut(&Object, &mut dyn Write) -> io::Result<()>,
{
    let transcript = manifest.identity_transcript()?;
    if transcript.len() > MAX_MANIFEST_BYTES {
        return Err(ContainerError::ResourceBudget);
    }
    output.write_all(MAGIC)?;
    output.write_all(&(transcript.len() as u32).to_be_bytes())?;
    output.write_all(&transcript)?;
    for object in canonical_objects(manifest) {
        let mut writer = HashingWriter {
            output,
            remaining: object.bytes,
            digest: Sha256::new(),
        };
        produce(object, &mut writer)?;
        if writer.remaining != 0 {
            return Err(ContainerError::ObjectLength(object.path.clone()));
        }
        if !format!("{:x}", writer.digest.finalize()).eq_ignore_ascii_case(&object.sha256) {
            return Err(ContainerError::ObjectDigest(object.path.clone()));
        }
    }
    Ok(())
}

/// Validate every streamed object and reject appended data. This is read-only:
/// installers must stage and authenticate separately before activation.
fn verify_container_impl<R: Read>(
    input: &mut R,
    max_input_bytes: Option<u64>,
) -> Result<Manifest, ContainerError> {
    let mut magic = [0; 8];
    input.read_exact(&mut magic)?;
    check_magic(&magic)?;
    let length = read_u32(input)? as usize;
    if length == 0 || length > MAX_MANIFEST_BYTES {
        return Err(ContainerError::ResourceBudget);
    }
    let mut transcript = vec![0; length];
    input.read_exact(&mut transcript)?;
    let manifest = parse_transcript(&transcript)?;
    // For unseekable inputs, reject an impossible declared envelope before
    // consuming any object bytes. The byte-budget reader still enforces the
    // actual input length and trailing-data probe during verification.
    if let Some(max_input_bytes) = max_input_bytes {
        let declared_bytes = manifest
            .objects
            .iter()
            .try_fold(12_u64 + length as u64, |total, object| {
                total.checked_add(object.bytes)
            })
            .ok_or(ContainerError::ResourceBudget)?;
        if declared_bytes > max_input_bytes {
            return Err(ContainerError::ResourceBudget);
        }
    }
    let mut buffer = [0u8; 64 * 1024];
    for object in canonical_objects(&manifest) {
        let mut digest = Sha256::new();
        let mut remaining = object.bytes;
        while remaining > 0 {
            let size = remaining.min(buffer.len() as u64) as usize;
            input.read_exact(&mut buffer[..size])?;
            digest.update(&buffer[..size]);
            remaining -= size as u64;
        }
        if !format!("{:x}", digest.finalize()).eq_ignore_ascii_case(&object.sha256) {
            return Err(ContainerError::ObjectDigest(object.path.clone()));
        }
    }
    let mut extra = [0];
    loop {
        match input.read(&mut extra) {
            Ok(0) => break,
            Ok(_) => return Err(ContainerError::TrailingBytes),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(ContainerError::Io(error)),
        }
    }
    Ok(manifest)
}

/// Read only the framing and manifest at the start of an envelope, returning
/// the manifest and the exact bytes consumed, so a caller can replay them in
/// front of the rest of the stream. Nothing is authenticated: the manifest
/// may only be used to skip work (for example a pack that is already
/// installed), never to trust or install anything.
pub fn read_manifest_header<R: Read>(
    input: &mut R,
    max_input_bytes: u64,
) -> Result<(Manifest, Vec<u8>), ContainerError> {
    let mut header = [0u8; 12];
    input.read_exact(&mut header)?;
    check_magic(header[..8].try_into().expect("eight bytes"))?;
    let length = u32::from_be_bytes(header[8..12].try_into().expect("four bytes")) as u64;
    if length == 0
        || length > MAX_MANIFEST_BYTES as u64
        || length > max_input_bytes.saturating_sub(12)
    {
        return Err(ContainerError::ResourceBudget);
    }
    let mut consumed = Vec::with_capacity(12 + length as usize);
    consumed.extend_from_slice(&header);
    consumed.resize(12 + length as usize, 0);
    input.read_exact(&mut consumed[12..])?;
    let manifest = parse_transcript(&consumed[12..])?;
    Ok((manifest, consumed))
}

/// Verify a complete envelope without a caller-specific byte quota.
pub fn verify_container<R: Read>(input: &mut R) -> Result<Manifest, ContainerError> {
    verify_container_impl(input, None)
}

struct ByteBudgetReader<'a, R> {
    source: &'a mut R,
    remaining: u64,
    exceeded: bool,
}

impl<R: Read> Read for ByteBudgetReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        if self.remaining == 0 {
            let mut probe = [0u8; 1];
            return match self.source.read(&mut probe)? {
                0 => Ok(0),
                _ => {
                    self.exceeded = true;
                    Err(io::Error::other("pack input exceeds byte budget"))
                }
            };
        }
        let allowed = self.remaining.min(buffer.len() as u64) as usize;
        let count = self.source.read(&mut buffer[..allowed])?;
        self.remaining -= count as u64;
        Ok(count)
    }
}

/// Verify an unseekable envelope with a hard input-byte ceiling and no
/// temporary files. The ceiling includes framing, manifest and all objects.
/// At the boundary one extra byte may be consumed to distinguish EOF from
/// an over-budget stream; no more than max_input_bytes are retained.
/// This checks local integrity, not publisher signatures or offline media.
pub fn verify_container_with_budget<R: Read>(
    input: &mut R,
    max_input_bytes: u64,
) -> Result<Manifest, ContainerError> {
    // Reject impossible transcript allocations before verify_container can
    // reserve memory from an attacker-controlled u32 length. Only the fixed
    // 12-byte header is read before this check, even for a nonseekable pipe.
    if max_input_bytes < 12 {
        return Err(ContainerError::ResourceBudget);
    }
    let mut header = [0u8; 12];
    input.read_exact(&mut header)?;
    check_magic(header[..8].try_into().expect("eight bytes"))?;
    let length = u32::from_be_bytes(header[8..12].try_into().unwrap()) as u64;
    if length == 0 || length > MAX_MANIFEST_BYTES as u64 || length > max_input_bytes - 12 {
        return Err(ContainerError::ResourceBudget);
    }
    let mut replay = io::Cursor::new(header).chain(input);
    let mut bounded = ByteBudgetReader {
        source: &mut replay,
        remaining: max_input_bytes,
        exceeded: false,
    };
    let result = verify_container_impl(&mut bounded, Some(max_input_bytes));
    if bounded.exceeded {
        return Err(ContainerError::ResourceBudget);
    }
    result
}

/// Stream every object of a v1 envelope through `visit` with its offset
/// from the start of the file, checking each object's length and SHA-256
/// and that nothing follows the last object. `visit` may read all, part or
/// none of an object; the rest is read and hashed for it. For converting
/// v1 packs to `FWPACK02` (ADR 0012); nothing is trusted until Ok.
pub fn visit_objects<R, F>(
    input: &mut R,
    max_input_bytes: u64,
    mut visit: F,
) -> Result<Manifest, ContainerError>
where
    R: Read,
    F: FnMut(&Object, u64, &mut dyn Read) -> io::Result<()>,
{
    let (manifest, consumed) = read_manifest_header(input, max_input_bytes)?;
    let mut offset = consumed.len() as u64;
    for object in canonical_objects(&manifest) {
        let mut reader = HashingReader {
            input: &mut *input,
            remaining: object.bytes,
            digest: Sha256::new(),
        };
        visit(object, offset, &mut reader)?;
        io::copy(&mut reader, &mut io::sink())?;
        if !format!("{:x}", reader.digest.finalize()).eq_ignore_ascii_case(&object.sha256) {
            return Err(ContainerError::ObjectDigest(object.path.clone()));
        }
        offset += object.bytes;
    }
    let mut extra = [0];
    loop {
        match input.read(&mut extra) {
            Ok(0) => return Ok(manifest),
            Ok(_) => return Err(ContainerError::TrailingBytes),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(ContainerError::Io(error)),
        }
    }
}

struct HashingReader<'a, R: ?Sized> {
    input: &'a mut R,
    remaining: u64,
    digest: Sha256,
}

impl<R: Read + ?Sized> Read for HashingReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            return Ok(0);
        }
        let allowed = self.remaining.min(buffer.len() as u64) as usize;
        let count = self.input.read(&mut buffer[..allowed])?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.digest.update(&buffer[..count]);
        self.remaining -= count as u64;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_verification_rejects_oversized_declared_transcript_before_allocation() {
        let mut header = b"FWPACK01".to_vec();
        header.extend_from_slice(&(MAX_MANIFEST_BYTES as u32).to_be_bytes());
        let mut input = io::Cursor::new(header);
        assert!(matches!(
            verify_container_with_budget(&mut input, 32),
            Err(ContainerError::ResourceBudget)
        ));
        assert_eq!(input.position(), 12);
    }

    #[test]
    fn bounded_verification_rejects_declared_payload_over_quota_before_reading_it() {
        let mut manifest = sample();
        manifest.objects[0].bytes = 1_000_000;
        let transcript = manifest.identity_transcript().unwrap();
        let mut forged = b"FWPACK01".to_vec();
        forged.extend_from_slice(&(transcript.len() as u32).to_be_bytes());
        forged.extend_from_slice(&transcript);
        let mut input = io::Cursor::new(forged.clone());
        assert!(matches!(
            verify_container_with_budget(&mut input, forged.len() as u64 + 100),
            Err(ContainerError::ResourceBudget)
        ));
        assert_eq!(input.position(), forged.len() as u64);

        let valid = envelope(&sample());
        let exact_budget = valid.len() as u64;
        assert!(verify_container_with_budget(&mut valid.as_slice(), exact_budget).is_ok());
        let mut one_byte_short = io::Cursor::new(valid);
        assert!(matches!(
            verify_container_with_budget(&mut one_byte_short, exact_budget - 1),
            Err(ContainerError::ResourceBudget)
        ));
        let transcript_length =
            u32::from_be_bytes(one_byte_short.get_ref()[8..12].try_into().unwrap()) as u64;
        assert_eq!(one_byte_short.position(), 12 + transcript_length);
    }

    fn sample() -> Manifest {
        Manifest {
            version: crate::manifest::FORMAT_VERSION,
            pack_id: "physics".into(),
            project: "enwiki".into(),
            snapshot: "20261001".into(),
            origin: Origin::Custom {
                definition_id: "test".into(),
            },
            metadata: crate::manifest::PackMetadata::synthetic_fixture(),
            objects: vec![
                Object {
                    path: "media/figure.svg".into(),
                    sha256: format!("{:x}", Sha256::digest(b"<svg/>")),
                    bytes: 6,
                },
                Object {
                    path: "articles/1.cbor".into(),
                    sha256: format!("{:x}", Sha256::digest(b"article")),
                    bytes: 7,
                },
            ],
        }
    }

    fn envelope(manifest: &Manifest) -> Vec<u8> {
        let mut bytes = Vec::new();
        write_container(&mut bytes, manifest, |object, output| {
            let payload: &[u8] = if object.path.starts_with("media/") {
                b"<svg/>"
            } else {
                b"article"
            };
            output.write_all(payload)
        })
        .unwrap();
        bytes
    }

    #[test]
    fn roundtrip_is_canonical_and_stream_verified() {
        let manifest = sample();
        let bytes = envelope(&manifest);
        assert_eq!(
            verify_container(&mut bytes.as_slice()).unwrap().pack_id,
            "physics"
        );
        let mut reordered = manifest.clone();
        reordered.objects.reverse();
        reordered.objects[0].sha256.make_ascii_uppercase();
        assert_eq!(envelope(&reordered), bytes);
    }

    #[test]
    fn rejects_truncation_corruption_and_appended_bytes() {
        let bytes = envelope(&sample());
        for cut in [0, 7, 11, bytes.len() - 1] {
            assert!(verify_container(&mut &bytes[..cut]).is_err());
        }
        let mut tampered = bytes.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(matches!(
            verify_container(&mut tampered.as_slice()),
            Err(ContainerError::ObjectDigest(_))
        ));
        let mut appended = bytes;
        appended.push(0);
        assert!(matches!(
            verify_container(&mut appended.as_slice()),
            Err(ContainerError::TrailingBytes)
        ));
    }

    #[test]
    fn rejects_wrong_producer_length_and_digest() {
        let mut bytes = Vec::new();
        let manifest = sample();
        let short = write_container(&mut bytes, &manifest, |_object, _out| Ok(()));
        assert!(matches!(short, Err(ContainerError::ObjectLength(_))));
        bytes.clear();
        let wrong = write_container(&mut bytes, &manifest, |object, out| {
            out.write_all(&vec![b'x'; object.bytes as usize])
        });
        assert!(matches!(wrong, Err(ContainerError::ObjectDigest(_))));
        bytes.clear();
        let long = write_container(&mut bytes, &manifest, |object, out| {
            out.write_all(&vec![b'x'; object.bytes as usize + 1])
        });
        assert!(matches!(long, Err(ContainerError::Io(_))));
    }

    /// UPD-004: a pack of another format version is named as such, newer
    /// or older, whichever part of the envelope says so; anything else that
    /// is malformed stays malformed.
    #[test]
    fn other_format_versions_are_told_apart_from_damage() {
        let verify = |bytes: Vec<u8>| verify_container(&mut bytes.as_slice());
        let header_end = 12 + TRANSCRIPT_PREFIX.len();
        let mut framing = envelope(&sample());
        framing[6..8].copy_from_slice(b"02");
        assert!(matches!(
            verify(framing.clone()),
            Err(ContainerError::UnsupportedFormat { newer: true })
        ));
        assert!(matches!(
            verify_container_with_budget(&mut framing.as_slice(), u64::MAX),
            Err(ContainerError::UnsupportedFormat { newer: true })
        ));
        framing[6..8].copy_from_slice(b"00");
        assert!(matches!(
            verify(framing.clone()),
            Err(ContainerError::UnsupportedFormat { newer: false })
        ));
        framing[6..8].copy_from_slice(b"x1");
        assert!(matches!(
            verify(framing),
            Err(ContainerError::InvalidHeader)
        ));

        // A transcript prefix naming version 3 (same length as v2).
        let mut prefix_v3 = envelope(&sample());
        prefix_v3[header_end - 2] = b'3';
        assert!(matches!(
            verify(prefix_v3),
            Err(ContainerError::UnsupportedFormat { newer: true })
        ));
        // A longer one, v12: what follows is not read as v2 fields.
        let mut prefix_v12 = envelope(&sample());
        let transcript_len = u32::from_be_bytes(prefix_v12[8..12].try_into().unwrap());
        prefix_v12.splice(header_end - 2..header_end - 1, *b"12");
        prefix_v12[8..12].copy_from_slice(&(transcript_len + 1).to_be_bytes());
        assert!(matches!(
            verify(prefix_v12),
            Err(ContainerError::UnsupportedFormat { newer: true })
        ));
        // A prefix that is not a version is damage, not a format.
        let mut garbled = envelope(&sample());
        garbled[header_end - 2] = b'x';
        assert!(matches!(
            verify(garbled),
            Err(ContainerError::InvalidTranscript)
        ));
    }

    #[test]
    fn rejects_forged_header_or_noncanonical_manifest() {
        let mut bytes = envelope(&sample());
        bytes[0] ^= 1;
        assert!(matches!(
            verify_container(&mut bytes.as_slice()),
            Err(ContainerError::InvalidHeader)
        ));
        let mut bytes = envelope(&sample());
        bytes[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(matches!(
            verify_container(&mut bytes.as_slice()),
            Err(ContainerError::ResourceBudget)
        ));
        let mut bytes = envelope(&sample());
        let header_end = 12 + TRANSCRIPT_PREFIX.len();
        bytes[header_end..header_end + 4]
            .copy_from_slice(&(crate::manifest::FORMAT_VERSION + 1).to_be_bytes());
        assert!(matches!(
            verify_container(&mut bytes.as_slice()),
            Err(ContainerError::UnsupportedFormat { newer: true })
        ));
        // Version 1 is no longer accepted, whether by version field or by
        // the v1 transcript domain prefix.
        let mut bytes = envelope(&sample());
        bytes[header_end..header_end + 4].copy_from_slice(&1u32.to_be_bytes());
        assert!(matches!(
            verify_container(&mut bytes.as_slice()),
            Err(ContainerError::UnsupportedFormat { newer: false })
        ));
        let mut bytes = envelope(&sample());
        let v = 12 + TRANSCRIPT_PREFIX.len() - 2;
        assert_eq!(bytes[v], b'2');
        bytes[v] = b'1';
        assert!(matches!(
            verify_container(&mut bytes.as_slice()),
            Err(ContainerError::UnsupportedFormat { newer: false })
        ));
    }
}
