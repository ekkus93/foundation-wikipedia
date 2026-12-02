//! PACK-002: read one table from a public Wikimedia SQL dump
//! (`<project>-<date>-<table>.sql.gz`), a row at a time.
//!
//! The dumps are `mysqldump` output: comments, `SET`/`DROP`/`LOCK`
//! statements, one `CREATE TABLE`, then `INSERT INTO ... VALUES (...),(...);`
//! statements. Only that shape is accepted. The table's column names must be
//! exactly the ones the caller expects (Wikimedia has changed table layouts,
//! e.g. `categorylinks` in 2025), so a changed schema fails instead of being
//! read with the wrong meaning. Strings, rows, statement heads and the
//! decompressed size are bounded; nothing is held beyond one row.

use std::fmt;
use std::io::{self, BufRead, BufReader, Read};

use sha2::{Digest, Sha256};

/// Longest single string value (page_props blobs are the largest).
pub const MAX_VALUE_BYTES: usize = 1 << 20;
/// Longest non-INSERT line (comments, SET, DROP, column definitions).
const MAX_HEAD_BYTES: usize = 64 * 1024;
/// Most values in one row.
const MAX_ROW_VALUES: usize = 64;
/// Most decompressed bytes read from one table (enwiki's largest is ~40 GB).
pub const MAX_DECOMPRESSED_BYTES: u64 = 256 * 1024 * 1024 * 1024;

/// One SQL value.
#[derive(Clone, Debug, PartialEq)]
pub enum SqlValue {
    Null,
    Int(i64),
    /// A number that is not a 64-bit integer (e.g. `page_random`).
    Real(f64),
    /// A quoted string, as raw bytes (the dumps are `CHARSET=binary`).
    Bytes(Vec<u8>),
}

impl SqlValue {
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Int(value) => u64::try_from(*value).ok(),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(value) => Some(value),
            _ => None,
        }
    }
}

/// The table a caller reads and the columns it expects, in order.
#[derive(Clone, Copy, Debug)]
pub struct SqlTable {
    pub name: &'static str,
    pub columns: &'static [&'static str],
}

#[derive(Debug)]
pub enum SqlDumpError {
    Io(io::Error),
    /// The file is not the expected `mysqldump` shape.
    Malformed(String),
    /// The table's columns differ from the expected ones.
    SchemaMismatch {
        table: &'static str,
        found: Vec<String>,
    },
    /// Rows for another table, or rows before the table's definition.
    UnexpectedTable(String),
    /// A row has the wrong number of values.
    RowWidth {
        expected: usize,
        found: usize,
    },
    /// A value or line is longer than the limits.
    TooLarge(&'static str),
    /// The caller rejected a row.
    Row(String),
}

impl fmt::Display for SqlDumpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "reading the SQL dump: {error}"),
            Self::Malformed(why) => write!(f, "the SQL dump is malformed: {why}"),
            Self::SchemaMismatch { table, found } => write!(
                f,
                "the {table} table has columns {} that this build does not read",
                found.join(", ")
            ),
            Self::UnexpectedTable(name) => write!(f, "unexpected rows for table {name}"),
            Self::RowWidth { expected, found } => {
                write!(f, "a row has {found} values, expected {expected}")
            }
            Self::TooLarge(what) => write!(f, "the SQL dump has an oversized {what}"),
            Self::Row(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for SqlDumpError {}

impl From<io::Error> for SqlDumpError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

fn malformed(why: impl Into<String>) -> SqlDumpError {
    SqlDumpError::Malformed(why.into())
}

/// What a read saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlReadSummary {
    pub rows: u64,
    /// SHA-256 of the bytes read (the compressed file, for [`read_gz_table`]).
    pub sha256: String,
    pub bytes: u64,
}

/// A reader that hashes and counts what passes through it.
struct Hashing<R> {
    inner: R,
    hasher: Sha256,
    bytes: u64,
}

impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        self.hasher.update(&buf[..read]);
        self.bytes += read as u64;
        Ok(read)
    }
}

/// Read a gzipped table dump, calling `row` for each row. The summary's
/// digest is of the compressed bytes, so it matches the dump's `SHA256SUMS`.
pub fn read_gz_table<R: Read>(
    compressed: R,
    table: &SqlTable,
    row: impl FnMut(&[SqlValue]) -> Result<(), SqlDumpError>,
) -> Result<SqlReadSummary, SqlDumpError> {
    let mut hashing = Hashing {
        inner: compressed,
        hasher: Sha256::new(),
        bytes: 0,
    };
    let rows = {
        let decoder = flate2::read::MultiGzDecoder::new(&mut hashing);
        let limited = decoder.take(MAX_DECOMPRESSED_BYTES + 1);
        read_table(BufReader::with_capacity(1 << 20, limited), table, row)?
    };
    // Hash any trailing bytes the decoder did not need.
    io::copy(&mut hashing, &mut io::sink())?;
    Ok(SqlReadSummary {
        rows,
        sha256: format!("{:x}", hashing.hasher.finalize()),
        bytes: hashing.bytes,
    })
}

/// Read an uncompressed table dump, calling `row` for each row; returns the
/// row count.
pub fn read_table<R: BufRead>(
    input: R,
    table: &SqlTable,
    mut row: impl FnMut(&[SqlValue]) -> Result<(), SqlDumpError>,
) -> Result<u64, SqlDumpError> {
    let mut reader = ByteReader {
        input,
        read: 0,
        limit: MAX_DECOMPRESSED_BYTES,
    };
    let create = format!("CREATE TABLE `{}` (", table.name);
    let insert = format!("INSERT INTO `{}` VALUES", table.name);
    let mut schema_seen = false;
    let mut rows = 0u64;
    let mut values = Vec::with_capacity(table.columns.len());
    loop {
        let Some((head, stop)) = reader.head()? else {
            break;
        };
        let text = std::str::from_utf8(&head).map_err(|_| malformed("a statement is not UTF-8"))?;
        let trimmed = text.trim();
        if stop == Stop::Paren && text == create {
            if schema_seen {
                return Err(malformed("the table is defined twice"));
            }
            let found = reader.columns()?;
            if found.len() != table.columns.len()
                || found.iter().zip(table.columns).any(|(a, b)| a != b)
            {
                return Err(SqlDumpError::SchemaMismatch {
                    table: table.name,
                    found,
                });
            }
            schema_seen = true;
        } else if trimmed.starts_with("INSERT INTO ") {
            let statement = text.strip_suffix('(').unwrap_or(text);
            if statement.trim_end() != insert {
                return Err(SqlDumpError::UnexpectedTable(
                    trimmed
                        .chars()
                        .take(80)
                        .collect::<String>()
                        .trim_end()
                        .to_owned(),
                ));
            }
            if !schema_seen {
                return Err(SqlDumpError::UnexpectedTable(table.name.to_owned()));
            }
            let mut first = stop == Stop::Paren;
            loop {
                if !first {
                    reader.skip_space()?;
                    if reader.next()? != Some(b'(') {
                        return Err(malformed("expected ( to start a row"));
                    }
                }
                first = false;
                values.clear();
                reader.tuple(&mut values)?;
                if values.len() != table.columns.len() {
                    return Err(SqlDumpError::RowWidth {
                        expected: table.columns.len(),
                        found: values.len(),
                    });
                }
                row(&values)?;
                rows += 1;
                reader.skip_space()?;
                match reader.next()? {
                    Some(b',') => continue,
                    Some(b';') => break,
                    _ => return Err(malformed("expected , or ; after a row")),
                }
            }
        } else if stop == Stop::Paren
            && !(trimmed.starts_with("--") || trimmed.starts_with("/*"))
            && (trimmed.starts_with("CREATE") || trimmed.starts_with("INSERT"))
        {
            return Err(SqlDumpError::UnexpectedTable(trimmed.to_owned()));
        } else if stop == Stop::Paren {
            // A comment or a one-line statement holding "(": skip the line.
            reader.rest_of_line()?;
        } else if !(trimmed.is_empty()
            || trimmed.starts_with("--")
            || (trimmed.starts_with("/*") && (trimmed.ends_with("*/") || trimmed.ends_with("*/;")))
            || (trimmed.ends_with(';')
                && ["SET ", "DROP TABLE ", "LOCK TABLES ", "UNLOCK TABLES"]
                    .iter()
                    .any(|start| trimmed.starts_with(start))))
        {
            return Err(malformed(format!(
                "unexpected statement {}",
                trimmed.chars().take(80).collect::<String>()
            )));
        }
    }
    if !schema_seen {
        return Err(malformed(format!("no CREATE TABLE for {}", table.name)));
    }
    Ok(rows)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Newline,
    Paren,
    End,
}

struct ByteReader<R> {
    input: R,
    read: u64,
    limit: u64,
}

impl<R: BufRead> ByteReader<R> {
    fn peek(&mut self) -> Result<Option<u8>, SqlDumpError> {
        Ok(self.input.fill_buf()?.first().copied())
    }

    fn next(&mut self) -> Result<Option<u8>, SqlDumpError> {
        let byte = self.peek()?;
        if byte.is_some() {
            self.input.consume(1);
            self.read += 1;
            if self.read > self.limit {
                return Err(SqlDumpError::TooLarge("table"));
            }
        }
        Ok(byte)
    }

    /// The start of the next statement: bytes up to a newline or a "(".
    fn head(&mut self) -> Result<Option<(Vec<u8>, Stop)>, SqlDumpError> {
        let mut head = Vec::new();
        loop {
            match self.next()? {
                None if head.is_empty() => return Ok(None),
                None => return Ok(Some((head, Stop::End))),
                Some(b'\n') => return Ok(Some((head, Stop::Newline))),
                Some(b'(') => {
                    head.push(b'(');
                    return Ok(Some((head, Stop::Paren)));
                }
                Some(byte) => {
                    if head.len() >= MAX_HEAD_BYTES {
                        return Err(SqlDumpError::TooLarge("line"));
                    }
                    head.push(byte);
                }
            }
        }
    }

    fn rest_of_line(&mut self) -> Result<(), SqlDumpError> {
        let mut length = 0;
        while let Some(byte) = self.next()? {
            if byte == b'\n' {
                return Ok(());
            }
            length += 1;
            if length > MAX_HEAD_BYTES {
                return Err(SqlDumpError::TooLarge("line"));
            }
        }
        Ok(())
    }

    fn line(&mut self) -> Result<Option<String>, SqlDumpError> {
        let mut line = Vec::new();
        loop {
            match self.next()? {
                None if line.is_empty() => return Ok(None),
                None | Some(b'\n') => break,
                Some(byte) => {
                    if line.len() >= MAX_HEAD_BYTES {
                        return Err(SqlDumpError::TooLarge("line"));
                    }
                    line.push(byte);
                }
            }
        }
        String::from_utf8(line)
            .map(Some)
            .map_err(|_| malformed("a table definition line is not UTF-8"))
    }

    /// Column names of a `CREATE TABLE`, then the rest of the statement.
    fn columns(&mut self) -> Result<Vec<String>, SqlDumpError> {
        self.rest_of_line()?;
        let mut columns = Vec::new();
        loop {
            let line = self
                .line()?
                .ok_or_else(|| malformed("the table definition does not end"))?;
            let trimmed = line.trim_start();
            if let Some(rest) = trimmed.strip_prefix('`') {
                let name = rest
                    .split_once('`')
                    .map(|(name, _)| name)
                    .ok_or_else(|| malformed("a column name is not closed"))?;
                if columns.len() >= MAX_ROW_VALUES {
                    return Err(SqlDumpError::TooLarge("table definition"));
                }
                columns.push(name.to_owned());
            } else if trimmed.starts_with(')') {
                if !trimmed.trim_end().ends_with(';') {
                    return Err(malformed("the table definition does not end with ;"));
                }
                return Ok(columns);
            } else if !(trimmed.starts_with("PRIMARY KEY")
                || trimmed.starts_with("KEY ")
                || trimmed.starts_with("UNIQUE KEY")
                || trimmed.starts_with("CONSTRAINT "))
            {
                return Err(malformed(format!(
                    "unexpected table definition line {}",
                    trimmed.chars().take(80).collect::<String>()
                )));
            }
        }
    }

    fn skip_space(&mut self) -> Result<(), SqlDumpError> {
        while let Some(byte) = self.peek()? {
            if !matches!(byte, b' ' | b'\n' | b'\r' | b'\t') {
                break;
            }
            self.next()?;
        }
        Ok(())
    }

    /// The values of one row; the opening "(" has been read.
    fn tuple(&mut self, values: &mut Vec<SqlValue>) -> Result<(), SqlDumpError> {
        loop {
            if values.len() >= MAX_ROW_VALUES {
                return Err(SqlDumpError::TooLarge("row"));
            }
            values.push(self.value()?);
            match self.next()? {
                Some(b',') => continue,
                Some(b')') => return Ok(()),
                _ => return Err(malformed("expected , or ) inside a row")),
            }
        }
    }

    fn value(&mut self) -> Result<SqlValue, SqlDumpError> {
        match self.peek()? {
            Some(b'\'') => {
                self.next()?;
                self.string()
            }
            Some(b'N') => {
                for expected in *b"NULL" {
                    if self.next()? != Some(expected) {
                        return Err(malformed("expected NULL"));
                    }
                }
                Ok(SqlValue::Null)
            }
            Some(b'-' | b'0'..=b'9') => {
                let mut text = String::new();
                while let Some(byte @ (b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')) =
                    self.peek()?
                {
                    if text.len() >= 64 {
                        return Err(SqlDumpError::TooLarge("number"));
                    }
                    text.push(byte as char);
                    self.next()?;
                }
                if let Ok(value) = text.parse::<i64>() {
                    return Ok(SqlValue::Int(value));
                }
                let digits_only = text.bytes().all(|b| b.is_ascii_digit() || b == b'-');
                match text.parse::<f64>() {
                    Ok(value) if !digits_only && value.is_finite() => Ok(SqlValue::Real(value)),
                    _ => Err(malformed(format!("bad number {text}"))),
                }
            }
            _ => Err(malformed("expected a value")),
        }
    }

    /// A quoted string; the opening quote has been read.
    fn string(&mut self) -> Result<SqlValue, SqlDumpError> {
        let mut bytes = Vec::new();
        loop {
            let byte = self
                .next()?
                .ok_or_else(|| malformed("a string does not end"))?;
            let byte = match byte {
                b'\'' => return Ok(SqlValue::Bytes(bytes)),
                b'\\' => match self.next()? {
                    Some(b'0') => 0,
                    Some(b'n') => b'\n',
                    Some(b'r') => b'\r',
                    Some(b't') => b'\t',
                    Some(b'b') => 8,
                    Some(b'Z') => 26,
                    Some(escaped @ (b'\'' | b'"' | b'\\' | b'%' | b'_')) => escaped,
                    _ => return Err(malformed("unknown escape in a string")),
                },
                other => other,
            };
            if bytes.len() >= MAX_VALUE_BYTES {
                return Err(SqlDumpError::TooLarge("string"));
            }
            bytes.push(byte);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const LINKS: SqlTable = SqlTable {
        name: "linktarget",
        columns: &["lt_id", "lt_namespace", "lt_title"],
    };

    const HEADER: &str = "/*M!999999\\- enable the sandbox mode */ \n\
        -- MariaDB dump 10.19\n\
        /*!40101 SET @OLD_CHARACTER_SET_CLIENT=@@CHARACTER_SET_CLIENT */;\n\
        /*!40101 SET NAMES utf8mb4 */;\n\
        \n\
        --\n\
        -- Table structure for table `linktarget`\n\
        --\n\
        \n\
        DROP TABLE IF EXISTS `linktarget`;\n\
        /*!40101 SET @saved_cs_client     = @@character_set_client */;\n\
        /*!40101 SET character_set_client = utf8mb4 */;\n\
        CREATE TABLE `linktarget` (\n\
        \x20 `lt_id` bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n\
        \x20 `lt_namespace` int(11) NOT NULL,\n\
        \x20 `lt_title` varbinary(255) NOT NULL,\n\
        \x20 PRIMARY KEY (`lt_id`),\n\
        \x20 UNIQUE KEY `lt_namespace_title` (`lt_namespace`,`lt_title`)\n\
        ) ENGINE=InnoDB AUTO_INCREMENT=3297942 DEFAULT CHARSET=binary;\n\
        /*!40101 SET character_set_client = @saved_cs_client */;\n\
        \n\
        LOCK TABLES `linktarget` WRITE;\n\
        /*!40000 ALTER TABLE `linktarget` DISABLE KEYS */;\n";

    const FOOTER: &str = "/*!40000 ALTER TABLE `linktarget` ENABLE KEYS */;\n\
        UNLOCK TABLES;\n\
        /*!40101 SET SQL_MODE=@OLD_SQL_MODE */;\n\
        \n\
        -- Dump completed on 2026-11-02  1:02:03\n";

    fn rows(sql: &str) -> Result<Vec<Vec<SqlValue>>, SqlDumpError> {
        let mut rows = Vec::new();
        read_table(sql.as_bytes(), &LINKS, |row| {
            rows.push(row.to_vec());
            Ok(())
        })?;
        Ok(rows)
    }

    fn text(value: &str) -> SqlValue {
        SqlValue::Bytes(value.as_bytes().to_vec())
    }

    #[test]
    fn rows_on_their_own_lines_and_on_the_insert_line_both_read() {
        let sql = format!(
            "{HEADER}INSERT INTO `linktarget` VALUES\n(1,14,'Physics'),\n(2,0,'It\\'s_a_\\\\_\\0x');\n\
             INSERT INTO `linktarget` VALUES (3,14,'Semi;colon,(paren)'),(4,-2,'');\n{FOOTER}"
        );
        assert_eq!(
            rows(&sql).unwrap(),
            vec![
                vec![SqlValue::Int(1), SqlValue::Int(14), text("Physics")],
                vec![SqlValue::Int(2), SqlValue::Int(0), text("It's_a_\\_\0x")],
                vec![
                    SqlValue::Int(3),
                    SqlValue::Int(14),
                    text("Semi;colon,(paren)")
                ],
                vec![SqlValue::Int(4), SqlValue::Int(-2), text("")],
            ]
        );
    }

    #[test]
    fn binary_strings_nulls_and_reals_read() {
        let mut sql = HEADER.as_bytes().to_vec();
        sql.extend_from_slice(
            b"INSERT INTO `linktarget` VALUES (1,NULL,'\xff\x01\t'),(2,0.75,'x');\n",
        );
        sql.extend_from_slice(FOOTER.as_bytes());
        let mut seen = Vec::new();
        read_table(sql.as_slice(), &LINKS, |row| {
            seen.push(row.to_vec());
            Ok(())
        })
        .unwrap();
        assert_eq!(seen[0][1], SqlValue::Null);
        assert_eq!(seen[0][2], SqlValue::Bytes(vec![0xff, 1, b'\t']));
        assert_eq!(seen[1][1], SqlValue::Real(0.75));
    }

    #[test]
    fn a_changed_schema_is_refused_before_any_row() {
        let sql = HEADER.replace("`lt_title` varbinary", "`lt_name` varbinary")
            + "INSERT INTO `linktarget` VALUES (1,14,'A');\n";
        let Err(SqlDumpError::SchemaMismatch { found, .. }) = rows(&sql) else {
            panic!("a renamed column must be refused");
        };
        assert_eq!(found, ["lt_id", "lt_namespace", "lt_name"]);
        let extra = HEADER.replace(
            "  `lt_title` varbinary(255) NOT NULL,\n",
            "  `lt_title` varbinary(255) NOT NULL,\n  `lt_extra` int NOT NULL,\n",
        );
        assert!(matches!(
            rows(&extra),
            Err(SqlDumpError::SchemaMismatch { .. })
        ));
    }

    #[test]
    fn rows_of_another_table_or_before_the_definition_are_refused() {
        let other = format!("{HEADER}INSERT INTO `page` VALUES (1,14,'A');\n{FOOTER}");
        assert!(matches!(
            rows(&other),
            Err(SqlDumpError::UnexpectedTable(_))
        ));
        let early = "INSERT INTO `linktarget` VALUES (1,14,'A');\n";
        assert!(matches!(rows(early), Err(SqlDumpError::UnexpectedTable(_))));
        let second_create = format!("{HEADER}CREATE TABLE `page` (\n) ENGINE=x;\n");
        assert!(matches!(
            rows(&second_create),
            Err(SqlDumpError::UnexpectedTable(_))
        ));
        assert!(matches!(rows(FOOTER), Err(SqlDumpError::Malformed(_))));
    }

    #[test]
    fn malformed_rows_and_statements_are_refused() {
        for body in [
            "INSERT INTO `linktarget` VALUES (1,14);\n",
            "INSERT INTO `linktarget` VALUES (1,14,'A',4);\n",
            "INSERT INTO `linktarget` VALUES (1,14,'A')\n",
            "INSERT INTO `linktarget` VALUES (1,14,'A'),;\n",
            "INSERT INTO `linktarget` VALUES (1,14,'unterminated);\n",
            "INSERT INTO `linktarget` VALUES (1,14,'bad \\q escape');\n",
            "INSERT INTO `linktarget` VALUES (1,14,NUL);\n",
            "INSERT INTO `linktarget` VALUES (1,1-4,'A');\n",
            "INSERT INTO `linktarget` VALUES (1,99999999999999999999,'A');\n",
            "INSERT INTO `linktarget` VALUES (1,14,A);\n",
            "DELETE FROM `linktarget`;\n",
            "UPDATE `linktarget` SET lt_title='x';\n",
        ] {
            let sql = format!("{HEADER}{body}{FOOTER}");
            assert!(rows(&sql).is_err(), "accepted {body:?}");
        }
    }

    #[test]
    fn oversized_strings_and_lines_are_refused() {
        let long = "x".repeat(MAX_VALUE_BYTES + 1);
        let sql = format!("{HEADER}INSERT INTO `linktarget` VALUES (1,14,'{long}');\n");
        assert!(matches!(rows(&sql), Err(SqlDumpError::TooLarge("string"))));
        let comment = format!("-- {}\n{HEADER}", "y".repeat(MAX_HEAD_BYTES + 1));
        assert!(matches!(rows(&comment), Err(SqlDumpError::TooLarge(_))));
    }

    #[test]
    fn a_caller_can_stop_at_a_row() {
        let sql = format!("{HEADER}INSERT INTO `linktarget` VALUES (1,14,'A'),(2,14,'B');\n");
        let result = read_table(sql.as_bytes(), &LINKS, |row| {
            if row[0] == SqlValue::Int(2) {
                Err(SqlDumpError::Row("stop".into()))
            } else {
                Ok(())
            }
        });
        assert!(matches!(result, Err(SqlDumpError::Row(_))));
    }

    #[test]
    fn a_gzipped_dump_reads_and_its_digest_is_of_the_compressed_file() {
        let sql =
            format!("{HEADER}INSERT INTO `linktarget` VALUES (1,14,'A'),(2,14,'B');\n{FOOTER}");
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(sql.as_bytes()).unwrap();
        let compressed = encoder.finish().unwrap();
        let summary = read_gz_table(compressed.as_slice(), &LINKS, |_| Ok(())).unwrap();
        assert_eq!(summary.rows, 2);
        assert_eq!(summary.bytes, compressed.len() as u64);
        assert_eq!(summary.sha256, format!("{:x}", Sha256::digest(&compressed)));
        let truncated = &compressed[..compressed.len() / 2];
        assert!(read_gz_table(truncated, &LINKS, |_| Ok(())).is_err());
    }
}
