//! REM-017.3: keeping the full-text index in few segments.
//!
//! FTS5 keeps its index as segments, one b-tree each, and every term a
//! search looks up costs one seek per segment. An install adds a segment
//! and FTS5 merges only a few of them itself, so a library built from many
//! packs ends with a dozen or more (20 for 23 packs on the host), and the
//! first search after a launch, which reads a cold file, pays a seek for
//! each. Merging them roughly halves that, and changes no result (the
//! merge rewrites the index, never what it says).
//!
//! The merge is not done inside an install (FTS5's `automerge` is off, so
//! an install only adds its segments). [`Library::merge_search_index`]
//! is a separate call the apps make after an install or a removal, and
//! when they open, so one merge serves a whole batch of installs and no
//! install has to wait for it:
//!
//! - It runs in steps of [`MERGE_STEP_PAGES`] pages of FTS5's own `merge`
//!   command, each step its own transaction, committed (WAL, `synchronous =
//!   NORMAL`, R-021) before the next starts. A crash or a stop between or
//!   inside steps leaves a valid index: the step in flight rolls back, the
//!   steps before it stay (a power loss may also roll back the latest of
//!   those). The next call carries on.
//! - Between steps no lock is held, so searches, reads, installs and
//!   removals interleave with a merge. A step holds the database for the
//!   time it takes to merge a few thousand pages.
//! - Before the first step the totals bm25 ranks with are counted again and
//!   set right if wrong (`ranking_totals`).
//! - Free database pages beyond what is worth keeping are then given back,
//!   in steps too (`Library::reclaim_free_pages`, REM-021.4).
//! - The work is the log-structured kind: segments of a level merge into
//!   the next level, so a pack added to a settled library merges only with
//!   segments of its own size, not with the whole index, and the write
//!   volume stays proportional to what was added (times the number of
//!   levels), not to the library. A settled library costs one cheap step.
//! - An update or removal only marks its entries deleted. FTS5 rewrites a
//!   segment to drop them once [`DELETE_MERGE_PERCENT`] of it is deleted;
//!   for the large segments that is a rewrite of most of the index, so it
//!   must not happen for every few packs updated (R-021).

use super::*;

/// Pages of segment data one merge step works through. One FTS5 page is
/// about 4 KB; a step took about 45 ms on the host's 560 MB index (so a
/// search that arrives mid-step waits no longer).
pub const MERGE_STEP_PAGES: i64 = 500;

/// The pause between steps, with no lock held. A mutex does not hand over
/// to a waiter that is not running yet, so without it a loop of steps keeps
/// the database from a search for the whole merge.
const STEP_PAUSE: std::time::Duration = std::time::Duration::from_millis(4);

/// Segments of a level FTS5 merges at once (two is the least it allows).
const USER_MERGE: i64 = 2;

/// The share of a segment that must be deleted entries before it is
/// rewritten without them. FTS5's default, 10, rewrote the whole index
/// after three packs of a 25-pack library were updated; dead entries cost
/// space until then, not correctness.
const DELETE_MERGE_PERCENT: i64 = 40;

/// Set the index's merge options. They are kept in the index, so a value
/// already there costs one read; an index made again has none.
pub(super) fn configure(conn: &Connection) -> Result<(), LibraryError> {
    for (key, value) in [
        // No merging inside an insert or delete: the merge call does it.
        ("automerge", 0),
        ("usermerge", USER_MERGE),
        ("deletemerge", DELETE_MERGE_PERCENT),
    ] {
        let set: Option<i64> = conn
            .query_row(
                "SELECT v FROM article_fts_config WHERE k = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        if set != Some(value) {
            conn.execute(
                "INSERT INTO article_fts(article_fts, rank) VALUES(?1, ?2)",
                params![key, value],
            )?;
        }
    }
    Ok(())
}

/// The most steps one call runs, so a call is bounded however the index
/// was left; a later call carries on.
const MAX_STEPS: u32 = 20_000;

/// What one [`Library::merge_search_index`] call did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchMerge {
    /// Segments before the call (`None` if the index could not be read).
    pub segments_before: Option<u32>,
    /// Segments after it.
    pub segments_after: Option<u32>,
    /// Merge steps that did work.
    pub steps: u32,
    /// Whether nothing was left to merge (false if stopped or limited).
    pub settled: bool,
}

/// The segment count recorded in an FTS5 structure record (`%_data` row
/// 10): a 4-byte cookie, an optional 4-byte version marker (`ff 00 00 01`),
/// then varints: levels, segments, write counter.
fn structure_segments(record: &[u8]) -> Option<u32> {
    fn varint(bytes: &[u8], at: &mut usize) -> Option<u64> {
        let mut value = 0u64;
        for i in 0..9 {
            let byte = *bytes.get(*at)?;
            *at += 1;
            if i == 8 {
                return Some((value << 8) | u64::from(byte));
            }
            value = (value << 7) | u64::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
    let mut at = 4;
    if record.get(at..at + 4) == Some(&[0xff, 0x00, 0x00, 0x01]) {
        at += 4;
    }
    let _levels = varint(record, &mut at)?;
    u32::try_from(varint(record, &mut at)?).ok()
}

impl Library {
    /// The number of segments in the search index, from its structure
    /// record (one row read). `None` if the record is not in the expected
    /// form.
    pub fn search_segments(&self) -> Result<Option<u32>, LibraryError> {
        segments_of(&lock(&self.conn))
    }

    /// Merge the search index's segments, in bounded steps (module docs).
    /// `cancelled` is asked before each step. Returns what was done; a
    /// stopped call is not an error, and a later call carries on. Does
    /// nothing while search needs a rebuild.
    pub fn merge_search_index(
        &self,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<SearchMerge, LibraryError> {
        let before = self.search_segments()?;
        let mut report = SearchMerge {
            segments_before: before,
            segments_after: before,
            steps: 0,
            settled: false,
        };
        if matches!(*lock(&self.search_health), SearchHealth::NeedsRebuild(_)) {
            self.reclaim_free_pages(cancelled)?;
            return Ok(report);
        }
        {
            // FTS5 merges a level only once it holds `usermerge` segments
            // (4 by default, so up to three would stay at every level).
            let _writer = lock(&self.writer);
            let conn = lock(&self.conn);
            configure(&conn)?;
            // REM-022: repairs the totals of a library changed before they
            // were kept.
            ranking_totals::recount(&conn)?;
        }
        while report.steps < MAX_STEPS {
            if cancelled() {
                break;
            }
            // The writer lock keeps an install, removal or index rebuild
            // from interleaving inside a step, and is dropped between
            // steps so they can run between two.
            let more = {
                let _writer = lock(&self.writer);
                let mut guard = lock(&self.conn);
                let conn = Unflushed::new(&mut guard)?;
                let changes = conn.0.total_changes();
                fault::hit(Op::Commit)?;
                conn.0.execute(
                    "INSERT INTO article_fts(article_fts, rank) VALUES('merge', ?1)",
                    params![MERGE_STEP_PAGES],
                )?;
                // FTS5: fewer than two changed rows means no work was left.
                conn.0.total_changes() - changes >= 2
            };
            if !more {
                report.settled = true;
                break;
            }
            report.steps += 1;
            std::thread::sleep(STEP_PAUSE);
        }
        // Last: merging segments is itself a source of free pages.
        self.reclaim_free_pages(cancelled)?;
        report.segments_after = self.search_segments()?;
        Ok(report)
    }
}

fn segments_of(conn: &Connection) -> Result<Option<u32>, LibraryError> {
    let record: Option<Vec<u8>> = conn
        .query_row(
            "SELECT block FROM article_fts_data WHERE id = 10",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(record.and_then(|record| structure_segments(&record)))
}
