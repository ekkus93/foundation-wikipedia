//! The record table of a `FWPACK02` article pack (`records.bin`, ADR 0012).
//!
//! It replaces the per-pack `catalog.sqlite`: for every article, where its
//! frame is in `articles.shard` and the frame's SHA-256, plus every
//! normalised title (article titles and redirects) that leads to it. The
//! installer copies these rows into the library database.
//!
//! ```text
//! "FWRECS01"
//! u64 BE  record count, then per record, by increasing page ID:
//!         u64 page ID, field title, u8 0|1 + u64 revision ID,
//!         u8 0|1 + field Wikidata ID, u64 frame offset, u64 frame bytes,
//!         32-byte frame SHA-256
//! u64 BE  title count, then per title, by increasing bytes:
//!         field normalised title, u64 page ID
//! ```
//!
//! A field is a `u64` BE length and UTF-8 bytes. Frames are contiguous from
//! offset 0 in page-ID order, so the table covers the whole shard.

use std::collections::BTreeSet;

pub const MAGIC: &[u8; 8] = b"FWRECS01";
pub const MAX_RECORDS: usize = 1_000_000;
pub const MAX_TITLES: usize = 4_000_000;
const MAX_TITLE_BYTES: usize = 1024;
const MAX_FRAME_BYTES: u64 = 64 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub page_id: u64,
    pub title: String,
    pub revision_id: Option<u64>,
    pub wikidata_id: Option<String>,
    pub frame_offset: u64,
    pub frame_bytes: u64,
    pub frame_sha256: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleEntry {
    pub normalized: String,
    pub page_id: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordTable {
    pub records: Vec<Record>,
    pub titles: Vec<TitleEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordTableError {
    Malformed,
    ResourceBudget,
    /// Records out of page-ID order, duplicated, or frames not contiguous.
    Order,
    /// A title out of order, duplicated, or leading to no record.
    Title,
    /// The frames do not cover the shard exactly.
    ShardSize,
}

impl std::fmt::Display for RecordTableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Malformed => "damaged article record table",
            Self::ResourceBudget => "article record table exceeds size limits",
            Self::Order => "article records out of order",
            Self::Title => "article title index is inconsistent",
            Self::ShardSize => "article records do not cover the shard",
        })
    }
}

impl std::error::Error for RecordTableError {}

fn valid_wikidata(value: &str) -> bool {
    value.len() > 1
        && value.len() <= 20
        && value.starts_with('Q')
        && value[1..].bytes().all(|b| b.is_ascii_digit())
}

fn valid_text(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_TITLE_BYTES && !value.chars().any(char::is_control)
}

fn put_field(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u64).to_be_bytes());
    out.extend_from_slice(value.as_bytes());
}

impl RecordTable {
    /// Check order, contiguity and title consistency, and that the frames
    /// cover a shard of `shard_bytes` exactly.
    pub fn validate(&self, shard_bytes: u64) -> Result<(), RecordTableError> {
        if self.records.len() > MAX_RECORDS || self.titles.len() > MAX_TITLES {
            return Err(RecordTableError::ResourceBudget);
        }
        let mut next_offset = 0_u64;
        let mut previous: Option<u64> = None;
        let mut pages = BTreeSet::new();
        for record in &self.records {
            if previous.is_some_and(|p| p >= record.page_id)
                || record.page_id == 0
                || record.frame_offset != next_offset
                || record.frame_bytes == 0
                || record.frame_bytes > MAX_FRAME_BYTES
            {
                return Err(RecordTableError::Order);
            }
            if !valid_text(&record.title)
                || record
                    .wikidata_id
                    .as_deref()
                    .is_some_and(|id| !valid_wikidata(id))
            {
                return Err(RecordTableError::Malformed);
            }
            next_offset = next_offset
                .checked_add(record.frame_bytes)
                .ok_or(RecordTableError::ResourceBudget)?;
            previous = Some(record.page_id);
            pages.insert(record.page_id);
        }
        if next_offset != shard_bytes {
            return Err(RecordTableError::ShardSize);
        }
        let mut previous: Option<&str> = None;
        for title in &self.titles {
            if !valid_text(&title.normalized)
                || previous.is_some_and(|p| p >= title.normalized.as_str())
                || !pages.contains(&title.page_id)
            {
                return Err(RecordTableError::Title);
            }
            previous = Some(&title.normalized);
        }
        Ok(())
    }

    pub fn encode(&self, shard_bytes: u64) -> Result<Vec<u8>, RecordTableError> {
        self.validate(shard_bytes)?;
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&(self.records.len() as u64).to_be_bytes());
        for record in &self.records {
            out.extend_from_slice(&record.page_id.to_be_bytes());
            put_field(&mut out, &record.title);
            match record.revision_id {
                None => out.push(0),
                Some(revision) => {
                    out.push(1);
                    out.extend_from_slice(&revision.to_be_bytes());
                }
            }
            match &record.wikidata_id {
                None => out.push(0),
                Some(id) => {
                    out.push(1);
                    put_field(&mut out, id);
                }
            }
            out.extend_from_slice(&record.frame_offset.to_be_bytes());
            out.extend_from_slice(&record.frame_bytes.to_be_bytes());
            out.extend_from_slice(&record.frame_sha256);
        }
        out.extend_from_slice(&(self.titles.len() as u64).to_be_bytes());
        for title in &self.titles {
            put_field(&mut out, &title.normalized);
            out.extend_from_slice(&title.page_id.to_be_bytes());
        }
        Ok(out)
    }

    /// Decode and validate against a shard of `shard_bytes`. The encoding
    /// has one spelling: a table that would re-encode differently is
    /// refused.
    pub fn decode(bytes: &[u8], shard_bytes: u64) -> Result<Self, RecordTableError> {
        let mut input = Input { bytes, at: 0 };
        if input.take(8)? != MAGIC {
            return Err(RecordTableError::Malformed);
        }
        let count = input.u64()?;
        if count > MAX_RECORDS as u64 {
            return Err(RecordTableError::ResourceBudget);
        }
        let mut records = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let page_id = input.u64()?;
            let title = input.field()?;
            let revision_id = match input.u8()? {
                0 => None,
                1 => Some(input.u64()?),
                _ => return Err(RecordTableError::Malformed),
            };
            let wikidata_id = match input.u8()? {
                0 => None,
                1 => Some(input.field()?),
                _ => return Err(RecordTableError::Malformed),
            };
            let frame_offset = input.u64()?;
            let frame_bytes = input.u64()?;
            let frame_sha256 = input.take(32)?.try_into().expect("thirty-two bytes");
            records.push(Record {
                page_id,
                title,
                revision_id,
                wikidata_id,
                frame_offset,
                frame_bytes,
                frame_sha256,
            });
        }
        let count = input.u64()?;
        if count > MAX_TITLES as u64 {
            return Err(RecordTableError::ResourceBudget);
        }
        let mut titles = Vec::with_capacity(count as usize);
        for _ in 0..count {
            titles.push(TitleEntry {
                normalized: input.field()?,
                page_id: input.u64()?,
            });
        }
        if input.at != bytes.len() {
            return Err(RecordTableError::Malformed);
        }
        let table = Self { records, titles };
        table.validate(shard_bytes)?;
        Ok(table)
    }
}

struct Input<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Input<'_> {
    fn take(&mut self, count: usize) -> Result<&[u8], RecordTableError> {
        let end = self
            .at
            .checked_add(count)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(RecordTableError::Malformed)?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, RecordTableError> {
        Ok(self.take(1)?[0])
    }

    fn u64(&mut self) -> Result<u64, RecordTableError> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().expect("eight")))
    }

    fn field(&mut self) -> Result<String, RecordTableError> {
        let length = self.u64()?;
        if length > MAX_TITLE_BYTES as u64 {
            return Err(RecordTableError::ResourceBudget);
        }
        String::from_utf8(self.take(length as usize)?.to_vec())
            .map_err(|_| RecordTableError::Malformed)
    }
}
