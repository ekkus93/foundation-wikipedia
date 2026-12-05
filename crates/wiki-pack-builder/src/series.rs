//! A subject too large for one pack, split into a series of pack
//! definitions.
//!
//! Large wikis publish their current-content dump as several members, each
//! holding a range of page IDs (`enwiki-2026-11-01-p10p1108870.xml.bz2`).
//! A build streams and checks its whole member, so each pack of a series takes
//! its articles from one member only. Then a build reads about 2.5 GB, not
//! the whole wiki. Within a member the articles are in title order and
//! shared evenly between as few packs as the size limit allows.

use std::collections::BTreeMap;

use crate::pack_build::{DumpSource, PackDefinition, DEFINITION_SCHEMA};
use crate::public_dump_pack::MAX_DUMP_PACK_ARTICLES;

/// One member of a dump generation: the page IDs it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DumpPart {
    pub first_page: u64,
    pub last_page: u64,
    pub member: String,
    pub sha256: String,
}

/// The members of one dump generation, from its `SHA256SUMS` inventory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeriesSource {
    pub project: String,
    pub language: String,
    /// `YYYY-MM-DD`.
    pub generation: String,
    pub inventory_sha256: String,
    /// In page-ID order; the ranges do not overlap.
    pub parts: Vec<DumpPart>,
}

/// Packs of a series and the articles no member holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Series {
    pub packs: Vec<PackDefinition>,
    /// Page IDs outside every member's range (for example created after
    /// the dump), with their titles.
    pub outside: Vec<(u64, String)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SeriesError {
    /// The inventory names no page-range member of the project.
    NoParts,
    /// A line of the inventory is not `<sha256>  <file>`.
    BadInventory(usize),
    /// Two members' page ranges overlap.
    Overlap(String, String),
    /// A pack size outside 1 to the pack limit.
    BadPackSize,
    /// A series name or identifier that would make an invalid definition.
    Invalid(String),
}

impl std::fmt::Display for SeriesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoParts => f.write_str(
                "the inventory lists no page-range member of this project and generation",
            ),
            Self::BadInventory(line) => write!(f, "inventory line {line} is not <sha256>  <file>"),
            Self::Overlap(a, b) => write!(f, "{a} and {b} hold overlapping page ranges"),
            Self::BadPackSize => write!(f, "pack size must be 1 to {MAX_DUMP_PACK_ARTICLES}"),
            Self::Invalid(why) => write!(f, "the series would make an invalid definition: {why}"),
        }
    }
}

impl std::error::Error for SeriesError {}

fn sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `p<first>p<last>` at the end of a member name, after `<project>-<generation>-`.
fn page_range(name: &str, prefix: &str) -> Option<(u64, u64)> {
    let range = name.strip_prefix(prefix)?.strip_suffix(".xml.bz2")?;
    let (first, last) = range.strip_prefix('p')?.split_once('p')?;
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(first) || !all_digits(last) {
        return None;
    }
    let (first, last) = (first.parse().ok()?, last.parse().ok()?);
    (first <= last).then_some((first, last))
}

impl SeriesSource {
    /// Read the page-range members of `project` from a generation's
    /// `SHA256SUMS` (other files, such as the inventory's own signature, are
    /// ignored). `inventory_sha256` is the SHA-256 of `inventory` itself.
    pub fn from_inventory(
        inventory: &str,
        inventory_sha256: &str,
        project: &str,
        language: &str,
        generation: &str,
    ) -> Result<Self, SeriesError> {
        let prefix = format!("{project}-{generation}-");
        let mut parts = Vec::new();
        for (number, line) in inventory.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let (digest, name) = line
                .split_once(char::is_whitespace)
                .map(|(digest, name)| (digest, name.trim_start().trim_start_matches('*')))
                .filter(|(digest, name)| {
                    sha256_hex(digest) && !name.is_empty() && !name.contains(['/', '\\'])
                })
                .ok_or(SeriesError::BadInventory(number + 1))?;
            if let Some((first_page, last_page)) = page_range(name, &prefix) {
                parts.push(DumpPart {
                    first_page,
                    last_page,
                    member: name.to_owned(),
                    sha256: digest.to_owned(),
                });
            }
        }
        if parts.is_empty() {
            return Err(SeriesError::NoParts);
        }
        parts.sort_by_key(|part| part.first_page);
        for pair in parts.windows(2) {
            if pair[1].first_page <= pair[0].last_page {
                return Err(SeriesError::Overlap(
                    pair[0].member.clone(),
                    pair[1].member.clone(),
                ));
            }
        }
        Ok(Self {
            project: project.to_owned(),
            language: language.to_owned(),
            generation: generation.to_owned(),
            inventory_sha256: inventory_sha256.to_owned(),
            parts,
        })
    }

    fn part_of(&self, page: u64) -> Option<usize> {
        let at = self.parts.partition_point(|part| part.first_page <= page);
        at.checked_sub(1)
            .filter(|&at| page <= self.parts[at].last_page)
    }
}

/// Split `articles` (page ID → title) into packs of at most `pack_size`,
/// each from one member: `<id_prefix>-NN`, named `<name> N of M`, with
/// `image_width` for reduced images.
pub fn split_series(
    articles: &BTreeMap<u64, String>,
    source: &SeriesSource,
    id_prefix: &str,
    name: &str,
    pack_size: usize,
    image_width: Option<u32>,
) -> Result<Series, SeriesError> {
    if pack_size == 0 || pack_size > MAX_DUMP_PACK_ARTICLES {
        return Err(SeriesError::BadPackSize);
    }
    let mut by_part: Vec<Vec<&str>> = vec![Vec::new(); source.parts.len()];
    let mut outside = Vec::new();
    for (id, title) in articles {
        match source.part_of(*id) {
            Some(at) => by_part[at].push(title),
            None => outside.push((*id, title.clone())),
        }
    }
    // Each member's articles in title order, shared evenly.
    let mut chunks: Vec<(usize, Vec<String>)> = Vec::new();
    for (at, titles) in by_part.iter_mut().enumerate() {
        if titles.is_empty() {
            continue;
        }
        titles.sort_unstable();
        let packs = titles.len().div_ceil(pack_size);
        let (base, extra) = (titles.len() / packs, titles.len() % packs);
        let mut start = 0;
        for k in 0..packs {
            let size = base + usize::from(k < extra);
            chunks.push((
                at,
                titles[start..start + size]
                    .iter()
                    .map(|t| (*t).to_owned())
                    .collect(),
            ));
            start += size;
        }
    }
    let total = chunks.len();
    let width = total.to_string().len().max(2);
    let mut packs = Vec::with_capacity(total);
    for (index, (at, include)) in chunks.into_iter().enumerate() {
        let part = &source.parts[at];
        let id = format!("{id_prefix}-{:0width$}", index + 1);
        let definition = PackDefinition {
            schema: DEFINITION_SCHEMA,
            definition_id: id.clone(),
            pack_id: id,
            name: format!("{name} {} of {total}", index + 1),
            project: source.project.clone(),
            language: source.language.clone(),
            source: DumpSource {
                generation: source.generation.clone(),
                inventory_sha256: source.inventory_sha256.clone(),
                member: part.member.clone(),
                member_sha256: part.sha256.clone(),
            },
            include,
            exclude: Vec::new(),
            categories: None,
            image_width,
        };
        definition
            .validate()
            .map_err(|error| SeriesError::Invalid(error.to_string()))?;
        packs.push(definition);
    }
    Ok(Series { packs, outside })
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

    fn source() -> SeriesSource {
        let inventory = format!(
            "{B}  enwiki-2026-11-01-p101p200.xml.bz2\n{A}  enwiki-2026-11-01-p1p100.xml.bz2\n{C}  enwiki-2026-11-01-p202p300.xml.bz2\n{A}  SHA256SUMS.sig\n"
        );
        SeriesSource::from_inventory(&inventory, C, "enwiki", "en", "2026-11-01").unwrap()
    }

    #[test]
    fn the_inventory_gives_the_members_in_page_order() {
        let source = source();
        let ranges: Vec<_> = source
            .parts
            .iter()
            .map(|p| (p.first_page, p.last_page, p.sha256.as_str()))
            .collect();
        assert_eq!(ranges, vec![(1, 100, A), (101, 200, B), (202, 300, C)]);
        assert_eq!(source.part_of(1), Some(0));
        assert_eq!(source.part_of(150), Some(1));
        assert_eq!(source.part_of(201), None);
        assert_eq!(source.part_of(301), None);
        assert_eq!(source.part_of(0), None);
        let overlapping = format!(
            "{A}  enwiki-2026-11-01-p1p100.xml.bz2\n{B}  enwiki-2026-11-01-p100p200.xml.bz2\n"
        );
        assert!(matches!(
            SeriesSource::from_inventory(&overlapping, C, "enwiki", "en", "2026-11-01"),
            Err(SeriesError::Overlap(_, _))
        ));
        assert_eq!(
            SeriesSource::from_inventory("not a line\n", C, "enwiki", "en", "2026-11-01"),
            Err(SeriesError::BadInventory(1))
        );
        // Another project's members are not this project's.
        assert_eq!(
            SeriesSource::from_inventory(
                &format!("{A}  dewiki-2026-11-01-p1p9.xml.bz2\n"),
                C,
                "enwiki",
                "en",
                "2026-11-01"
            ),
            Err(SeriesError::NoParts)
        );
    }

    #[test]
    fn each_pack_comes_from_one_member_with_even_title_ordered_shares() {
        let mut articles = BTreeMap::new();
        // Seven in the first member, two in the second, one in the gap, one
        // after the last.
        for (id, title) in [
            (1, "Ring"),
            (2, "Algebra"),
            (3, "Group"),
            (4, "Field"),
            (5, "Module"),
            (6, "Lattice"),
            (7, "Category"),
            (150, "Topology"),
            (120, "Knot"),
            (201, "Gap article"),
            (999, "Newer article"),
        ] {
            articles.insert(id, title.to_owned());
        }
        let series =
            split_series(&articles, &source(), "enwiki-maths", "Mathematics", 3, None).unwrap();
        let packs: Vec<(&str, &str, &str, Vec<&str>)> = series
            .packs
            .iter()
            .map(|p| {
                (
                    p.pack_id.as_str(),
                    p.name.as_str(),
                    p.source.member.as_str(),
                    p.include.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        // 7 articles at 3 a pack: 3 packs of 3, 2 and 2, in title order.
        assert_eq!(
            packs,
            vec![
                (
                    "enwiki-maths-01",
                    "Mathematics 1 of 4",
                    "enwiki-2026-11-01-p1p100.xml.bz2",
                    vec!["Algebra", "Category", "Field"]
                ),
                (
                    "enwiki-maths-02",
                    "Mathematics 2 of 4",
                    "enwiki-2026-11-01-p1p100.xml.bz2",
                    vec!["Group", "Lattice"]
                ),
                (
                    "enwiki-maths-03",
                    "Mathematics 3 of 4",
                    "enwiki-2026-11-01-p1p100.xml.bz2",
                    vec!["Module", "Ring"]
                ),
                (
                    "enwiki-maths-04",
                    "Mathematics 4 of 4",
                    "enwiki-2026-11-01-p101p200.xml.bz2",
                    vec!["Knot", "Topology"]
                ),
            ]
        );
        assert_eq!(series.packs[3].source.member_sha256, B);
        assert_eq!(series.packs[0].source.inventory_sha256, C);
        assert_eq!(
            series.outside,
            vec![
                (201, "Gap article".to_owned()),
                (999, "Newer article".to_owned())
            ]
        );
        // The same input gives the same series.
        assert_eq!(
            split_series(&articles, &source(), "enwiki-maths", "Mathematics", 3, None).unwrap(),
            series
        );
        assert_eq!(
            split_series(&articles, &source(), "enwiki-maths", "Mathematics", 0, None),
            Err(SeriesError::BadPackSize)
        );
        assert_eq!(
            split_series(
                &articles,
                &source(),
                "enwiki-maths",
                "Mathematics",
                501,
                None
            ),
            Err(SeriesError::BadPackSize)
        );
        assert!(matches!(
            split_series(&articles, &source(), "Bad Prefix", "Mathematics", 3, None),
            Err(SeriesError::Invalid(_))
        ));
    }
}
