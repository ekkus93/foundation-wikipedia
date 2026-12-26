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
//! FTS5 never merges as it goes (`automerge` is off), but it does merge a
//! whole level, inside the insert that fills it, once the level holds 16
//! segments (`crisismerge`), and then the next level if that filled it too.
//! Left alone, a batch of installs builds up to a cascade: in a batch of 49
//! real packs the last one rewrote everything the batch had added (REM-021.6).
//! So an install merges too, between its own transactions
//! (`Library::merge_during_install`): a level is merged once it holds
//! [`BATCH_SEGMENTS`], in steps, and never left to reach 16. Only level 0,
//! the segments one insert adds, can reach 16 inside a transaction, and
//! merging those costs about what the transaction itself wrote.
//!
//! [`Library::merge_search_index`] joins what is left into as few segments
//! as it can. It is a separate call the apps make after an install or a
//! removal, and when they open, so one such merge serves a whole batch:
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

/// Segments of a level an install lets build up before it merges them. Lower
/// writes more (every entry is rewritten once a level); higher leaves less
/// room below the 16 at which FTS5 merges inside an insert.
const BATCH_SEGMENTS: u32 = 10;

/// Steps an install runs after each batch of articles. A batch of 256 real
/// articles adds some 500 pages of index, so these keep well ahead of what
/// the levels need (about four times the pages added), while a merge of a
/// large level is spread over many batches.
const STEPS_PER_BATCH: u32 = 4;

/// Segments of a level an install does not go on with, however many steps
/// that takes: a transaction may add one or two to a level above 0.
const MOST_SEGMENTS: u32 = 14;

/// The share of a segment that must be deleted entries before it is
/// rewritten without them. FTS5's default, 10, rewrote the whole index
/// after three packs of a 25-pack library were updated; dead entries cost
/// space until then, not correctness.
const DELETE_MERGE_PERCENT: i64 = 40;

/// Set the index's merge options. They are kept in the index, so a value
/// already there costs one read; an index made again has none.
pub(super) fn configure(conn: &Connection) -> Result<(), LibraryError> {
    set_options(conn, USER_MERGE)
}

/// `user_merge`: the fewest segments of a level a merge step joins.
fn set_options(conn: &Connection, user_merge: i64) -> Result<(), LibraryError> {
    for (key, value) in [
        // No merging inside an insert or delete: the merge steps do it.
        ("automerge", 0),
        ("usermerge", user_merge),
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

/// One level of the index, from the structure record.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Level {
    /// Segments of an incremental merge of this level under way.
    merging: u32,
    segments: u32,
    /// Entries of its segments, and how many of them are deleted.
    entries: u64,
    deleted: u64,
}

/// The levels recorded in an FTS5 structure record (`%_data` row 10): a
/// 4-byte cookie, an optional 4-byte version marker (`ff 00 00 01`), then
/// varints: levels, segments, write counter; for each level the segments
/// being merged and the segment count; for each segment its id and first and
/// last page, and with the marker (`contentless_delete`) two origins,
/// tombstone pages, deleted entries and entries.
fn structure_levels(record: &[u8]) -> Option<Vec<Level>> {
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
    let small = |value: u64| u32::try_from(value).ok();
    let mut at = 4;
    let origins = record.get(at..at + 4) == Some(&[0xff, 0x00, 0x00, 0x01]);
    if origins {
        at += 4;
    }
    // FTS5 keeps at most 2000 segments, and so no more levels than that.
    let count = varint(record, &mut at).filter(|&n| n <= 2000)?;
    let _segments = varint(record, &mut at)?;
    let _written = varint(record, &mut at)?;
    let mut levels = Vec::new();
    for _ in 0..count {
        let merging = small(varint(record, &mut at)?)?;
        let segments = varint(record, &mut at).filter(|&n| n <= 2000)?;
        let mut level = Level {
            merging,
            segments: small(segments)?,
            ..Level::default()
        };
        for _ in 0..segments {
            for _ in 0..3 {
                varint(record, &mut at)?;
            }
            if origins {
                for _ in 0..3 {
                    varint(record, &mut at)?;
                }
                level.deleted = level.deleted.saturating_add(varint(record, &mut at)?);
                level.entries = level.entries.saturating_add(varint(record, &mut at)?);
            }
        }
        levels.push(level);
    }
    Some(levels)
}

/// Whether a merge step would find work while installing: a merge under way,
/// a level of [`BATCH_SEGMENTS`], or one with enough deleted entries to be
/// rewritten (what FTS5's `merge` command itself looks for).
fn merge_due(levels: &[Level]) -> bool {
    levels.iter().any(|level| {
        level.merging > 0
            || level.segments >= BATCH_SEGMENTS
            || (level.entries > 0
                && level.deleted.saturating_mul(100) / level.entries >= DELETE_MERGE_PERCENT as u64)
    })
}

/// Read one row; `None` if the record is not in the expected form.
fn levels_of(conn: &Connection) -> Result<Option<Vec<Level>>, LibraryError> {
    let record: Option<Vec<u8>> = conn
        .query_row(
            "SELECT block FROM article_fts_data WHERE id = 10",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(record.and_then(|record| structure_levels(&record)))
}

/// One step of FTS5's `merge` command in a transaction of its own, committed
/// unflushed. Returns whether it found work.
fn merge_step(conn: &mut Connection) -> Result<bool, LibraryError> {
    let conn = Unflushed::new(conn)?;
    // Between two steps.
    fault::hit(Op::Commit)?;
    let tx = conn.0.transaction()?;
    let changes = tx.total_changes();
    tx.execute(
        "INSERT INTO article_fts(article_fts, rank) VALUES('merge', ?1)",
        params![MERGE_STEP_PAGES],
    )?;
    // FTS5: fewer than two changed rows means no work was left.
    let worked = tx.total_changes() - changes >= 2;
    // Inside a step (`commit` is a fault point too).
    commit(tx)?;
    Ok(worked)
}

impl Library {
    /// The number of segments in the search index, from its structure
    /// record (one row read). `None` if the record is not in the expected
    /// form.
    pub fn search_segments(&self) -> Result<Option<u32>, LibraryError> {
        Ok(levels_of(&*self.reader()?)?
            .map(|levels| levels.iter().map(|level| level.segments).sum()))
    }

    /// Merge what a batch of installs would otherwise build up to a cascade
    /// (module docs). The caller holds the writer lock; the database is not
    /// held between steps. Runs up to [`STEPS_PER_BATCH`] steps, and more
    /// only while a level holds [`MOST_SEGMENTS`].
    pub(super) fn merge_during_install(&self) -> Result<(), LibraryError> {
        if matches!(*lock(&self.search_health), SearchHealth::NeedsRebuild(_)) {
            return Ok(());
        }
        for step in 0..MAX_STEPS {
            self.bound_log();
            {
                let mut conn = lock(&self.conn);
                let Some(levels) = levels_of(&conn)? else {
                    return Ok(());
                };
                let full = levels.iter().any(|level| level.segments >= MOST_SEGMENTS);
                if !merge_due(&levels) || (step >= STEPS_PER_BATCH && !full) {
                    return Ok(());
                }
                set_options(&conn, i64::from(BATCH_SEGMENTS))?;
                if !merge_step(&mut conn)? {
                    return Ok(());
                }
            }
            std::thread::sleep(STEP_PAUSE);
        }
        Ok(())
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
            // REM-022: repairs the totals of a library changed before they
            // were kept.
            let _writer = lock(&self.writer);
            ranking_totals::recount(&lock(&self.conn))?;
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
                let mut conn = lock(&self.conn);
                // FTS5 merges a level only once it holds `usermerge`
                // segments, and an install between two steps raises it.
                configure(&conn)?;
                merge_step(&mut conn)?
            };
            if !more {
                report.settled = true;
                break;
            }
            report.steps += 1;
            self.bound_log();
            std::thread::sleep(STEP_PAUSE);
        }
        // Last: merging segments is itself a source of free pages.
        self.reclaim_free_pages(cancelled)?;
        report.segments_after = self.search_segments()?;
        Ok(report)
    }
}
