//! REM-022: the totals bm25 ranks with, kept to the entries the index holds.
//!
//! bm25 weighs a word by how many entries there are and divides by their
//! average length. FTS5 keeps both in one "averages" record (`%_data` row 1:
//! the number of entries, then the tokens of each column, as varints). On a
//! `contentless_delete=1` table the bundled SQLite (3.46.0) does not take a
//! deleted entry out of it, so every removal and update left the library
//! ranking with entries it no longer had, for good: a merge does not reset
//! it, and only a rebuild did (SQLite 3.54.0 corrects this for new deletes).
//!
//! The store therefore writes the record itself:
//!
//! - Every delete of search entries goes through [`delete_entries`], which
//!   takes their lengths (`%_docsize`) out of the record in the transaction
//!   that deletes them. It writes the totals from before the delete less
//!   those lengths, whatever FTS5 did meanwhile, so an SQLite that corrects
//!   the record itself does not have them subtracted twice.
//! - [`recount`] adds up `%_docsize`, which holds exactly the live entries,
//!   for a library already wrong. The search merge runs it.
//!
//! FTS5 keeps the totals in memory inside a transaction and writes them when
//! it flushes. Its `flush` command does that and forgets them, so the record
//! read here is current and FTS5 reads back the one written here.

use rusqlite::{params, Connection, OptionalExtension};

use super::LibraryError;
use crate::fault::{self, Op};

/// The number of entries, then the tokens of the title and body columns.
type Totals = [u64; 3];

/// The varints of an FTS5 record, or `None` if it does not hold exactly `N`.
fn varints<const N: usize>(record: &[u8]) -> Option<[u64; N]> {
    let mut values = [0; N];
    let mut bytes = record.iter();
    for value in &mut values {
        loop {
            let byte = *bytes.next()?;
            *value = (*value << 7) | u64::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                break;
            }
        }
    }
    bytes.next().is_none().then_some(values)
}

/// SQLite's varint, for values below 2^56.
fn push_varint(out: &mut Vec<u8>, value: u64) {
    let bits = 64 - value.leading_zeros();
    for group in (1..bits.div_ceil(7)).rev() {
        out.push(0x80 | ((value >> (7 * group)) & 0x7f) as u8);
    }
    out.push((value & 0x7f) as u8);
}

/// Write out what FTS5 holds in memory, the totals included.
fn flush(conn: &Connection) -> Result<(), LibraryError> {
    conn.execute("INSERT INTO article_fts(article_fts) VALUES('flush')", [])?;
    Ok(())
}

/// The averages record, or `None` if it is not in the expected form.
fn recorded(conn: &Connection) -> Result<Option<Totals>, LibraryError> {
    let record: Option<Vec<u8>> = conn
        .query_row(
            "SELECT block FROM article_fts_data WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(record.and_then(|record| {
        // FTS5 writes a new index's record empty.
        if record.is_empty() {
            Some([0; 3])
        } else {
            varints(&record)
        }
    }))
}

fn write(conn: &Connection, totals: Totals) -> Result<(), LibraryError> {
    let mut record = Vec::new();
    for value in totals {
        push_varint(&mut record, value);
    }
    conn.execute(
        "UPDATE article_fts_data SET block = ?1 WHERE id = 1",
        params![record],
    )?;
    Ok(())
}

/// Delete the search entries `rowids` and take them out of the totals. Call
/// it inside the transaction that stops referring to them.
pub(super) fn delete_entries(conn: &Connection, rowids: &[i64]) -> Result<(), LibraryError> {
    if rowids.is_empty() {
        return Ok(());
    }
    flush(conn)?;
    let before = recorded(conn)?;
    let mut length = conn.prepare("SELECT sz FROM article_fts_docsize WHERE id = ?1")?;
    let mut delete = conn.prepare("DELETE FROM article_fts WHERE rowid = ?1")?;
    let mut gone: Totals = [0; 3];
    for rowid in rowids {
        let record: Option<Vec<u8>> = length
            .query_row(params![rowid], |row| row.get(0))
            .optional()?;
        if let Some([title, body]) = record.as_deref().and_then(varints) {
            gone = [gone[0] + 1, gone[1] + title, gone[2] + body];
        }
        delete.execute(params![rowid])?;
    }
    flush(conn)?;
    // A record in another form is left to FTS5.
    if let Some(before) = before {
        let after = std::array::from_fn(|n| before[n].saturating_sub(gone[n]));
        write(conn, after)?;
    }
    Ok(())
}

/// Set the totals to those of the live entries, if they differ: the repair of
/// a library that was updated or had packs removed before they were kept.
/// Returns whether it wrote. Call it outside a transaction. It reads every
/// entry's length record, not the index.
pub(super) fn recount(conn: &Connection) -> Result<bool, LibraryError> {
    let mut live: Totals = [0; 3];
    let mut lengths = conn.prepare("SELECT sz FROM article_fts_docsize")?;
    let mut rows = lengths.query([])?;
    while let Some(row) = rows.next()? {
        let record: Vec<u8> = row.get(0)?;
        // A damaged index is for the health check and a rebuild.
        let Some([title, body]) = varints(&record) else {
            return Ok(false);
        };
        live = [live[0] + 1, live[1] + title, live[2] + body];
    }
    if recorded(conn)?.is_none_or(|totals| totals == live) {
        return Ok(false);
    }
    fault::hit(Op::Commit)?;
    write(conn, live)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_are_written_as_sqlite_reads_them() {
        for value in [0, 1, 127, 128, 16_383, 16_384, 233_145, (1 << 56) - 1] {
            let mut record = Vec::new();
            push_varint(&mut record, value);
            assert_eq!(varints(&record), Some([value]), "{value}: {record:?}");
        }
        let mut record = Vec::new();
        for value in [3, 128, 16_385] {
            push_varint(&mut record, value);
        }
        assert_eq!(record, [3, 0x81, 0x00, 0x81, 0x80, 0x01]);
        assert_eq!(varints::<2>(&record), None);
        assert_eq!(varints::<4>(&record), None);
    }
}
