//! `FWPACK02` framing (ADR 0012).
//!
//! ```text
//! "FWPACK02"
//! u32 BE  transcript length (1 B to 64 MiB)
//!         version-3 identity transcript
//! u8      signature count (0 to MAX_SIGNATURES)
//!         per signature: 8-byte key ID, 64-byte Ed25519 signature
//!         objects: raw bytes, in transcript (path) order, nothing between
//! ```
//!
//! Everything a reader needs to decide trust comes before the first object
//! byte. Object offsets follow from the header length and object sizes.

use std::io::{self, Read, Write};

use sha2::{Digest, Sha256};

use super::manifest::{Counts, Manifest, ManifestError, Object, PackKind, TRANSCRIPT_PREFIX};
use super::signature::EmbeddedSignature;
use crate::manifest::{License, Origin, SourceKind, SourceSnapshot};

pub const MAGIC: &[u8; 8] = b"FWPACK02";
pub const MAX_TRANSCRIPT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_SIGNATURES: usize = 4;
const SIGNATURE_BYTES: usize = 8 + 64;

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
    /// Another framing generation: `newer` when a later app made it.
    UnsupportedFormat {
        newer: bool,
    },
}

impl std::fmt::Display for ContainerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "pack read failed: {error}"),
            Self::Manifest(error) => write!(f, "invalid pack manifest: {error:?}"),
            Self::InvalidHeader => f.write_str("not a pack file"),
            Self::InvalidTranscript => f.write_str("damaged pack manifest"),
            Self::ResourceBudget => f.write_str("pack exceeds size limits"),
            Self::ObjectLength(path) => write!(f, "pack object {path} has the wrong length"),
            Self::ObjectDigest(path) => write!(f, "pack object {path} is damaged"),
            Self::TrailingBytes => f.write_str("pack has data after its last object"),
            Self::UnsupportedFormat { newer: true } => {
                f.write_str("pack made by a newer version of the app")
            }
            Self::UnsupportedFormat { newer: false } => {
                f.write_str("pack in an older format this app no longer reads")
            }
        }
    }
}

impl std::error::Error for ContainerError {}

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

/// A pack's header: everything before its first object byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub manifest: Manifest,
    /// SHA-256 of the identity transcript: the pack's identity.
    pub digest: [u8; 32],
    pub signatures: Vec<EmbeddedSignature>,
    /// Bytes from the start of the file to the first object.
    pub length: u64,
}

impl Header {
    pub fn digest_hex(&self) -> String {
        crate::signature::hex(&self.digest)
    }

    /// Every object with its offset from the start of the file.
    pub fn object_offsets(&self) -> Vec<(&Object, u64)> {
        let mut offset = self.length;
        self.manifest
            .canonical_objects()
            .into_iter()
            .map(|object| {
                let at = offset;
                offset += object.bytes;
                (object, at)
            })
            .collect()
    }

    /// The whole file's length.
    pub fn file_bytes(&self) -> u64 {
        self.length + self.manifest.payload_bytes()
    }
}

fn framing_version(magic: &[u8; 8]) -> Option<u32> {
    let digits = magic.strip_prefix(b"FWPACK")?;
    digits
        .iter()
        .all(u8::is_ascii_digit)
        .then(|| u32::from(digits[0] - b'0') * 10 + u32::from(digits[1] - b'0'))
}

/// Read and check a header, consuming exactly its bytes. Nothing is
/// trusted yet: signatures are checked by [`super::signature::verify`] and
/// object bytes by [`read_objects`].
pub fn read_header<R: Read>(input: &mut R, max_file_bytes: u64) -> Result<Header, ContainerError> {
    let mut magic = [0; 8];
    input.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(match framing_version(&magic) {
            Some(found) => ContainerError::UnsupportedFormat { newer: found > 2 },
            None => ContainerError::InvalidHeader,
        });
    }
    let mut length = [0; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    if length == 0 || length > MAX_TRANSCRIPT_BYTES || length as u64 > max_file_bytes {
        return Err(ContainerError::ResourceBudget);
    }
    let mut transcript = vec![0; length];
    input.read_exact(&mut transcript)?;
    let manifest = parse_transcript(&transcript)?;
    let mut count = [0];
    input.read_exact(&mut count)?;
    let count = count[0] as usize;
    if count > MAX_SIGNATURES {
        return Err(ContainerError::ResourceBudget);
    }
    let mut signatures = Vec::with_capacity(count);
    for _ in 0..count {
        let mut bytes = [0; SIGNATURE_BYTES];
        input.read_exact(&mut bytes)?;
        signatures.push(EmbeddedSignature {
            key_id: bytes[..8].try_into().expect("eight bytes"),
            signature: bytes[8..].try_into().expect("sixty-four bytes"),
        });
    }
    let header = Header {
        digest: Sha256::digest(&transcript).into(),
        manifest,
        signatures,
        length: (8 + 4 + length + 1 + count * SIGNATURE_BYTES) as u64,
    };
    if header.file_bytes() > max_file_bytes {
        return Err(ContainerError::ResourceBudget);
    }
    Ok(header)
}

/// Feeds an object's bytes to the caller while hashing them.
pub struct ObjectReader<'a, R> {
    input: &'a mut R,
    remaining: u64,
    digest: Sha256,
}

impl<R: Read> ObjectReader<'_, R> {
    /// Bytes of this object not yet read.
    pub fn remaining(&self) -> u64 {
        self.remaining
    }
}

impl<R: Read> Read for ObjectReader<'_, R> {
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

/// Stream every object after `header` through `visit`, in order, checking
/// each one's length and SHA-256, then require the input to end. `visit`
/// may read all, part or none of an object; the rest is read and hashed
/// for it. An object is only good once `visit` has returned and its digest
/// matched: callers must not publish anything until this returns Ok.
pub fn read_objects<R, F>(
    input: &mut R,
    header: &Header,
    mut visit: F,
) -> Result<(), ContainerError>
where
    R: Read,
    F: FnMut(&Object, u64, &mut ObjectReader<'_, R>) -> Result<(), ContainerError>,
{
    for (object, offset) in header.object_offsets() {
        let mut reader = ObjectReader {
            input,
            remaining: object.bytes,
            digest: Sha256::new(),
        };
        visit(object, offset, &mut reader)?;
        io::copy(&mut reader, &mut io::sink()).map_err(|error| {
            if error.kind() == io::ErrorKind::UnexpectedEof {
                ContainerError::ObjectLength(object.path.clone())
            } else {
                ContainerError::Io(error)
            }
        })?;
        let digest = crate::signature::hex(&reader.digest.finalize());
        if digest != object.sha256 {
            return Err(ContainerError::ObjectDigest(object.path.clone()));
        }
    }
    let mut extra = [0];
    loop {
        match input.read(&mut extra) {
            Ok(0) => return Ok(()),
            Ok(_) => return Err(ContainerError::TrailingBytes),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(ContainerError::Io(error)),
        }
    }
}

/// Read a whole pack, checking its header and every object's length and
/// SHA-256, and that nothing follows. Signatures are not checked here (see
/// [`super::signature::verify`]). Returns the header.
pub fn verify_pack<R: Read>(input: &mut R, max_file_bytes: u64) -> Result<Header, ContainerError> {
    let header = read_header(input, max_file_bytes)?;
    read_objects(input, &header, |_, _, _| Ok(()))?;
    Ok(header)
}

/// Write a pack. `produce` writes each object's bytes; their lengths and
/// digests are checked against the manifest. A failed write leaves a
/// partial file: publish only after Ok.
pub fn write_pack<W, F>(
    output: &mut W,
    manifest: &Manifest,
    signatures: &[EmbeddedSignature],
    mut produce: F,
) -> Result<(), ContainerError>
where
    W: Write,
    F: FnMut(&Object, &mut dyn Write) -> io::Result<()>,
{
    let transcript = manifest.identity_transcript()?;
    if transcript.len() > MAX_TRANSCRIPT_BYTES || signatures.len() > MAX_SIGNATURES {
        return Err(ContainerError::ResourceBudget);
    }
    output.write_all(MAGIC)?;
    output.write_all(&(transcript.len() as u32).to_be_bytes())?;
    output.write_all(&transcript)?;
    output.write_all(&[signatures.len() as u8])?;
    for signature in signatures {
        output.write_all(&signature.key_id)?;
        output.write_all(&signature.signature)?;
    }
    for object in manifest.canonical_objects() {
        let mut writer = HashingWriter {
            output: &mut *output,
            remaining: object.bytes,
            digest: Sha256::new(),
        };
        produce(object, &mut writer)?;
        if writer.remaining != 0 {
            return Err(ContainerError::ObjectLength(object.path.clone()));
        }
        if crate::signature::hex(&writer.digest.finalize()) != object.sha256 {
            return Err(ContainerError::ObjectDigest(object.path.clone()));
        }
    }
    Ok(())
}

struct HashingWriter<'a, W: ?Sized> {
    output: &'a mut W,
    remaining: u64,
    digest: Sha256,
}

impl<W: Write + ?Sized> Write for HashingWriter<'_, W> {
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

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, count: usize) -> Result<&[u8], ContainerError> {
        let end = self
            .at
            .checked_add(count)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(ContainerError::InvalidTranscript)?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, ContainerError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, ContainerError> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().expect("four")))
    }

    fn u64(&mut self) -> Result<u64, ContainerError> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().expect("eight")))
    }

    fn field(&mut self) -> Result<String, ContainerError> {
        let length = self.u64()?;
        if length > 4096 {
            return Err(ContainerError::ResourceBudget);
        }
        String::from_utf8(self.take(length as usize)?.to_vec())
            .map_err(|_| ContainerError::InvalidTranscript)
    }
}

fn parse_transcript(bytes: &[u8]) -> Result<Manifest, ContainerError> {
    if !bytes.starts_with(TRANSCRIPT_PREFIX) {
        return Err(ContainerError::InvalidTranscript);
    }
    let mut input = Cursor {
        bytes,
        at: TRANSCRIPT_PREFIX.len(),
    };
    // Every FWPACK02 pack so far has manifest version 3: a later one is
    // from a newer app; an earlier one was never written.
    match input.u32()? {
        super::manifest::MANIFEST_VERSION => {}
        found if found > super::manifest::MANIFEST_VERSION => {
            return Err(ContainerError::UnsupportedFormat { newer: true })
        }
        _ => return Err(ContainerError::InvalidTranscript),
    }
    let pack_id = input.field()?;
    let project = input.field()?;
    let snapshot = input.field()?;
    let origin = match input.u8()? {
        1 => Origin::Official {
            publisher: input.field()?,
        },
        2 => Origin::Custom {
            definition_id: input.field()?,
        },
        _ => return Err(ContainerError::InvalidTranscript),
    };
    let kind = PackKind::from_tag(input.u8()?).ok_or(ContainerError::InvalidTranscript)?;
    let lineage = input.field()?;
    let version = input.u64()?;
    let volume_count = input.u64()?;
    if volume_count > super::manifest::MAX_IMAGE_VOLUMES as u64 {
        return Err(ContainerError::ResourceBudget);
    }
    let mut image_volumes = Vec::new();
    for _ in 0..volume_count {
        image_volumes.push(input.field()?);
    }
    let source_kind = SourceKind::from_tag(input.u8()?).ok_or(ContainerError::InvalidTranscript)?;
    let source = SourceSnapshot {
        kind: source_kind,
        snapshot_id: input.field()?,
        manifest_sha256: input.field()?,
    };
    let definition_sha256 = input.field()?;
    let text_spdx = input.field()?;
    let attribution_object = match input.u8()? {
        0 => None,
        1 => Some(input.field()?),
        _ => return Err(ContainerError::InvalidTranscript),
    };
    let counts = Counts {
        articles: input.u64()?,
        titles: input.u64()?,
        images: input.u64()?,
    };
    let object_count = input.u64()?;
    if object_count == 0 || object_count > super::manifest::MAX_VOLUME_IMAGES as u64 + 1 {
        return Err(ContainerError::ResourceBudget);
    }
    let mut objects = Vec::with_capacity(object_count as usize);
    for _ in 0..object_count {
        objects.push(Object {
            path: input.field()?,
            sha256: input.field()?,
            bytes: input.u64()?,
        });
    }
    if input.at != bytes.len() {
        return Err(ContainerError::InvalidTranscript);
    }
    let manifest = Manifest {
        pack_id,
        project,
        snapshot,
        origin,
        kind,
        lineage,
        version,
        image_volumes,
        source,
        definition_sha256,
        license: License {
            text_spdx,
            attribution_object,
        },
        counts,
        objects,
    };
    // One spelling only: reject reordered objects or alternate encodings.
    if manifest.identity_transcript()? != bytes {
        return Err(ContainerError::InvalidTranscript);
    }
    Ok(manifest)
}
