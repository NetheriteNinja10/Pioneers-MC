//! Just enough read-only SQLite to list the Modrinth App's instances without
//! bundling a database engine: whole tables, including a write-ahead log.

use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Text(String),
    Other,
}

impl Value {
    pub fn text(&self) -> &str {
        match self {
            Value::Text(s) => s,
            _ => "",
        }
    }
}

pub type Row = HashMap<String, Value>;

pub struct Database {
    file: Vec<u8>,
    /// Pages committed to the write-ahead log but not yet in the file.
    log: HashMap<u32, Vec<u8>>,
    size: usize,
    usable: usize,
}

fn be32(b: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_be_bytes(b.get(at..at + 4).context("truncated database")?.try_into()?))
}

fn be16(b: &[u8], at: usize) -> Result<usize> {
    Ok(u16::from_be_bytes(b.get(at..at + 2).context("truncated database")?.try_into()?) as usize)
}

fn varint(b: &[u8], at: &mut usize) -> Result<u64> {
    let mut v = 0u64;
    for i in 0..9 {
        let byte = *b.get(*at).context("truncated database")?;
        *at += 1;
        if i == 8 {
            return Ok((v << 8) | byte as u64);
        }
        v = (v << 7) | (byte & 0x7f) as u64;
        if byte < 0x80 {
            break;
        }
    }
    Ok(v)
}

fn record(b: &[u8]) -> Result<Vec<Value>> {
    let mut at = 0;
    let header = varint(b, &mut at)? as usize;
    let mut body = header;
    let mut out = Vec::new();
    while at < header {
        let kind = varint(b, &mut at)?;
        let len = match kind {
            0 | 8 | 9 => 0,
            1..=4 => kind as usize,
            5 => 6,
            6 | 7 => 8,
            n if n >= 12 => ((n - 12) / 2) as usize,
            _ => bail!("bad record"),
        };
        let data = body.checked_add(len).and_then(|end| b.get(body..end)).context("truncated record")?;
        body += len;
        out.push(match kind {
            0 => Value::Null,
            8 => Value::Int(0),
            9 => Value::Int(1),
            1..=6 => Value::Int(data.iter().skip(1).fold(data[0] as i8 as i64, |v, &x| (v << 8) | x as i64)),
            n if n >= 13 && n % 2 == 1 => Value::Text(String::from_utf8_lossy(data).into_owned()),
            _ => Value::Other,
        });
    }
    Ok(out)
}

/// Column names from a CREATE TABLE statement.
fn columns(sql: &str) -> Vec<String> {
    let plain: String = sql.lines().map(|l| l.split("--").next().unwrap_or("")).collect::<Vec<_>>().join("\n");
    let Some((_, body)) = plain.split_once('(') else { return Vec::new() };
    let (mut parts, mut depth, mut start) = (Vec::new(), 0i32, 0);
    for (i, c) in body.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        if depth < 0 {
            parts.push(&body[start..i]);
            break;
        }
    }
    parts
        .iter()
        .filter_map(|p| p.split([' ', '\t', '\r', '\n', '(']).find(|w| !w.is_empty()))
        .filter(|w| !["PRIMARY", "UNIQUE", "FOREIGN", "CHECK", "CONSTRAINT"].iter().any(|k| w.eq_ignore_ascii_case(k)))
        .map(|w| w.trim_matches(['"', '`', '[', ']']).to_string())
        .collect()
}

impl Database {
    pub fn open(path: &Path) -> Result<Database> {
        let size_of = std::fs::metadata(path)?.len();
        if size_of > 256 << 20 {
            bail!("database is too large");
        }
        let file = std::fs::read(path)?;
        if !file.starts_with(b"SQLite format 3\0") {
            bail!("not a SQLite database");
        }
        let size = match be16(&file, 16)? {
            1 => 65536,
            n => n,
        };
        let usable = size.saturating_sub(*file.get(20).context("truncated database")? as usize);
        if usable < 480 {
            bail!("bad page size");
        }
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        let log = std::fs::read(wal).map(|w| committed(&w, size)).unwrap_or_default();
        Ok(Database { file, log, size, usable })
    }

    fn page(&self, n: u32) -> Result<&[u8]> {
        if let Some(p) = self.log.get(&n) {
            return Ok(p);
        }
        let start = (n as usize).checked_sub(1).context("bad page number")? * self.size;
        self.file.get(start..start + self.size).context("missing page")
    }

    /// The full payload of a leaf cell, following overflow pages.
    fn payload(&self, page: &[u8], mut at: usize, len: usize) -> Result<Vec<u8>> {
        let u = self.usable;
        let local = if len <= u - 35 {
            len
        } else {
            let min = (u - 12) * 32 / 255 - 23;
            let k = min + (len - min) % (u - 4);
            if k <= u - 35 {
                k
            } else {
                min
            }
        };
        let mut out = page.get(at..at + local).context("truncated cell")?.to_vec();
        at += local;
        if local < len {
            let mut next = be32(page, at)?;
            while next != 0 && out.len() < len {
                let p = self.page(next)?;
                let take = (len - out.len()).min(u - 4);
                out.extend_from_slice(p.get(4..4 + take).context("truncated overflow")?);
                next = be32(p, 0)?;
            }
        }
        Ok(out)
    }

    fn walk(&self, n: u32, depth: u32, out: &mut Vec<(i64, Vec<Value>)>) -> Result<()> {
        if depth > 20 || out.len() > 100_000 {
            bail!("damaged database");
        }
        let page = self.page(n)?;
        let head = if n == 1 { 100 } else { 0 };
        let kind = *page.get(head).context("empty page")?;
        let cells = be16(page, head + 3)?;
        let pointers = head + if kind == 5 { 12 } else { 8 };
        for i in 0..cells {
            let mut at = be16(page, pointers + i * 2)?;
            match kind {
                5 => self.walk(be32(page, at)?, depth + 1, out)?,
                13 => {
                    let len = varint(page, &mut at)? as usize;
                    if len > 8 << 20 {
                        bail!("row is too large");
                    }
                    let rowid = varint(page, &mut at)? as i64;
                    out.push((rowid, record(&self.payload(page, at, len)?)?));
                }
                _ => bail!("not a table page"),
            }
        }
        if kind == 5 {
            self.walk(be32(page, head + 8)?, depth + 1, out)?;
        }
        Ok(())
    }

    /// Every row of a table by column name, or None if there is no such table.
    pub fn table(&self, name: &str) -> Result<Option<Vec<Row>>> {
        let mut master = Vec::new();
        self.walk(1, 0, &mut master)?;
        let found = master.iter().map(|(_, r)| r).find(|r| r.len() >= 5 && r[0].text() == "table" && r[1].text() == name);
        let Some(entry) = found else { return Ok(None) };
        let Value::Int(root) = entry[3] else { bail!("bad schema") };
        let names = columns(entry[4].text());
        let mut rows = Vec::new();
        self.walk(root as u32, 0, &mut rows)?;
        Ok(Some(
            rows.into_iter()
                .map(|(_, values)| names.iter().cloned().zip(values.into_iter().chain(std::iter::repeat(Value::Null))).collect())
                .collect(),
        ))
    }
}

fn committed(wal: &[u8], size: usize) -> HashMap<u32, Vec<u8>> {
    let mut done = HashMap::new();
    if wal.len() < 32 || be32(wal, 8).ok() != Some(size as u32) {
        return done;
    }
    let mut pending = Vec::new();
    for frame in wal[32..].chunks_exact(24 + size) {
        // Frames from before the last checkpoint carry other salts.
        if frame[8..16] != wal[16..24] {
            break;
        }
        let (Ok(page), Ok(commit)) = (be32(frame, 0), be32(frame, 4)) else { break };
        pending.push((page, frame[24..].to_vec()));
        if commit != 0 {
            done.extend(pending.drain(..));
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_names() {
        let sql = "CREATE TABLE \"t\" (\n id TEXT NOT NULL, -- a, b\n n INTEGER DEFAULT (1 + 2),\n `x` BLOB,\n PRIMARY KEY (id, n)\n)";
        assert_eq!(columns(sql), ["id", "n", "x"]);
    }
}
