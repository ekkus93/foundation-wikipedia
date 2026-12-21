//! REM-017.3: reading the search index's small, always-needed tables once
//! after the library opens.
//!
//! bm25 ranking reads the length record (`article_fts_docsize`) of every
//! article a query matches. Those records sit on pages spread through the
//! whole database file, so on a cold file each match costs a random page
//! read: "speed of light" on the A54's 233,145-article library matched
//! 5,516 articles and read 846 of the table's 850 pages, about a second on
//! the SD card, while the two words' own index entries were 0.5 MB.
//!
//! [`Library::warm_search`] reads every length record, and the term index
//! (`article_fts_idx`) a query uses to find those entries, so the first
//! search finds those pages already in memory. It changes nothing; it runs
//! in steps with no lock held between them, so a search that arrives
//! meanwhile waits for one step at most; and it stops when asked. The apps
//! call it off the main thread after opening the library.

use super::*;

/// Length records one step reads (about 15 pages of the table).
const WARM_STEP_ROWS: i64 = 4_096;

/// The pause between steps, with no lock held (see the merge's).
const STEP_PAUSE: std::time::Duration = std::time::Duration::from_millis(2);

/// What one [`Library::warm_search`] call read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchWarm {
    /// Length records read.
    pub length_rows: u64,
    /// Term-index rows read.
    pub index_rows: u64,
    /// Whether `cancelled` stopped it before it read everything.
    pub stopped: bool,
}

impl Library {
    /// Read the search index's length records and term index once (module
    /// docs). `cancelled` is asked before each step. Does nothing while
    /// search needs a rebuild.
    pub fn warm_search(&self, cancelled: &dyn Fn() -> bool) -> Result<SearchWarm, LibraryError> {
        let mut report = SearchWarm::default();
        if matches!(*lock(&self.search_health), SearchHealth::NeedsRebuild(_)) {
            return Ok(report);
        }
        let (low, high): (Option<i64>, Option<i64>) = lock(&self.conn).query_row(
            "SELECT min(id), max(id) FROM article_fts_docsize",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if let (Some(low), Some(high)) = (low, high) {
            let mut start = low;
            while start <= high {
                if cancelled() {
                    report.stopped = true;
                    return Ok(report);
                }
                let end = start.saturating_add(WARM_STEP_ROWS - 1);
                // `length(sz)` makes SQLite load each row's page.
                let rows: i64 = lock(&self.conn).query_row(
                    "SELECT count(length(sz)) FROM article_fts_docsize
                     WHERE id BETWEEN ?1 AND ?2",
                    params![start, end],
                    |row| row.get(0),
                )?;
                report.length_rows += rows as u64;
                start = end.saturating_add(1);
                std::thread::sleep(STEP_PAUSE);
            }
        }
        if cancelled() {
            report.stopped = true;
            return Ok(report);
        }
        let rows: i64 = lock(&self.conn).query_row(
            "SELECT count(length(term)) FROM article_fts_idx",
            [],
            |row| row.get(0),
        )?;
        report.index_rows = rows as u64;
        Ok(report)
    }
}
