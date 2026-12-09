//! HTTP with retries, hash-checked parallel downloads.

use crate::core::{file_hash, hex, Cancel};
use anyhow::{anyhow, bail, Context, Result};
use serde::de::DeserializeOwned;
use sha1::{Digest, Sha1};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const USER_AGENT: &str = "PioneersMC/0.1 (+https://github.com/NetheriteNinja10/Pioneers-MC)";
const RETRIES: u32 = 4;
const WORKERS: usize = 12;
const BUF: usize = 32 * 1024;

#[derive(Clone, Default, Debug)]
pub struct Item {
    pub url: String,
    pub path: PathBuf,
    pub sha1: String,
    pub size: u64,
}

#[derive(Clone, Copy)]
pub struct Progress {
    pub files: usize,
    pub total_files: usize,
    pub bytes: u64,
    pub total_bytes: u64,
}

/// A non-200 answer.
#[derive(Debug)]
pub struct HttpError {
    pub url: String,
    pub status: u16,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GET {}: HTTP {}", self.url, self.status)
    }
}
impl std::error::Error for HttpError {}

pub fn status_of(e: &anyhow::Error) -> Option<u16> {
    e.downcast_ref::<HttpError>().map(|h| h.status)
}

/// Upgrades plain http except for loopback addresses (used by tests).
fn fix_url(url: &str) -> String {
    match url.strip_prefix("http://") {
        Some(rest) if !(rest.starts_with("127.0.0.1") || rest.starts_with("localhost") || rest.starts_with("[::1]")) => {
            format!("https://{rest}")
        }
        _ => url.to_string(),
    }
}

/// Percent-encodes a query string value.
pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[derive(Clone)]
pub struct Client {
    agent: ureq::Agent,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Client {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_global(Some(Duration::from_secs(15 * 60)))
            .max_idle_connections_per_host(WORKERS)
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .build();
        Client { agent: config.into() }
    }

    fn reader(&self, url: &str, headers: &[(&str, &str)]) -> Result<impl Read> {
        let url = fix_url(url);
        let mut req = self.agent.get(&url);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let res = req.call().with_context(|| format!("GET {url}"))?;
        let status = res.status().as_u16();
        if status != 200 {
            return Err(HttpError { url, status }.into());
        }
        Ok(res.into_body().into_with_config().limit(u64::MAX).reader())
    }

    /// POSTs a JSON body and returns (status, body).
    pub fn post_json(&self, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<(u16, Vec<u8>)> {
        let url = fix_url(url);
        let mut req = self.agent.post(&url).header("content-type", "application/json");
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let mut res = req.send(body).with_context(|| format!("POST {url}"))?;
        let status = res.status().as_u16();
        let out = res.body_mut().with_config().limit(64 << 20).read_to_vec()?;
        Ok((status, out))
    }

    fn retry<T>(&self, cancel: &Cancel, mut f: impl FnMut() -> Result<T>) -> Result<T> {
        let mut attempt = 0;
        loop {
            cancel.check()?;
            match f() {
                Ok(v) => return Ok(v),
                Err(e) => {
                    let retryable = match status_of(&e) {
                        Some(s) => s >= 500 || s == 429 || s == 408,
                        None => !cancel.cancelled(),
                    };
                    if !retryable || attempt >= RETRIES {
                        return Err(e);
                    }
                    std::thread::sleep(Duration::from_millis(300 << attempt));
                    attempt += 1;
                }
            }
        }
    }

    pub fn get_bytes_with(&self, cancel: &Cancel, url: &str, headers: &[(&str, &str)]) -> Result<Vec<u8>> {
        self.retry(cancel, || {
            let mut out = Vec::new();
            self.reader(url, headers)?.take(256 << 20).read_to_end(&mut out)?;
            Ok(out)
        })
    }

    /// One attempt, no retries and a size limit: for small files the launcher can do without.
    pub fn get_bytes_quick(&self, url: &str, most: u64) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        self.reader(url, &[])?.take(most + 1).read_to_end(&mut out)?;
        if out.len() as u64 > most {
            bail!("GET {url}: more than {most} bytes");
        }
        Ok(out)
    }

    pub fn get_bytes(&self, cancel: &Cancel, url: &str) -> Result<Vec<u8>> {
        self.get_bytes_with(cancel, url, &[])
    }

    pub fn get_json<T: DeserializeOwned>(&self, cancel: &Cancel, url: &str) -> Result<T> {
        let b = self.get_bytes(cancel, url)?;
        serde_json::from_slice(&b).with_context(|| format!("GET {url}: bad JSON"))
    }

    /// Downloads one file unless a good copy is already there.
    pub fn file(&self, cancel: &Cancel, item: &Item) -> Result<()> {
        self.file_with(cancel, item, &|_| {})
    }

    fn file_with(&self, cancel: &Cancel, item: &Item, on_bytes: &dyn Fn(i64)) -> Result<()> {
        if exists(item) {
            return Ok(());
        }
        if item.url.is_empty() {
            bail!("no download URL for {}", item.path.display());
        }
        self.retry(cancel, || {
            let mut got = 0i64;
            let r = self.fetch_once(cancel, item, &mut |n| {
                got += n;
                on_bytes(n);
            });
            if r.is_err() {
                on_bytes(-got);
            }
            r
        })
    }

    fn fetch_once(&self, cancel: &Cancel, item: &Item, on_bytes: &mut dyn FnMut(i64)) -> Result<()> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = item.path.parent().ok_or_else(|| anyhow!("bad download path"))?;
        fs::create_dir_all(dir)?;
        let mut reader = self.reader(&item.url, &[])?;
        let name = item.path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
        let tmp = dir.join(format!("{name}.{}-{}.part", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let result = (|| -> Result<()> {
            let mut out = fs::File::create(&tmp)?;
            let mut hash = Sha1::new();
            let mut size = 0u64;
            let mut buf = vec![0u8; BUF];
            loop {
                cancel.check()?;
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                hash.update(&buf[..n]);
                size += n as u64;
                on_bytes(n as i64);
            }
            drop(out);
            if item.size > 0 && size != item.size {
                bail!("{}: expected {} bytes, got {size}", item.url, item.size);
            }
            if !item.sha1.is_empty() && !hex(&hash.finalize()).eq_ignore_ascii_case(&item.sha1) {
                bail!("{}: SHA-1 mismatch", item.url);
            }
            fs::rename(&tmp, &item.path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }

    /// Downloads everything missing, in parallel. The first error stops the rest.
    pub fn fetch(&self, cancel: &Cancel, items: &[Item], progress: &(dyn Fn(Progress) + Sync)) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        let todo: Vec<&Item> = items.iter().filter(|i| seen.insert(i.path.clone()) && !exists(i)).collect();
        if todo.is_empty() {
            return Ok(());
        }
        let total_bytes: u64 = todo.iter().map(|i| i.size).sum();
        let (next, files, bytes) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicU64::new(0));
        let failure: Mutex<Option<anyhow::Error>> = Mutex::new(None);
        let stop = cancel.clone();
        let abort = Cancel::default();
        let last = Mutex::new(Instant::now());
        let report = |force: bool| {
            let mut l = last.lock().unwrap();
            if !force && l.elapsed() < Duration::from_millis(150) {
                return;
            }
            *l = Instant::now();
            progress(Progress {
                files: files.load(Ordering::Relaxed),
                total_files: todo.len(),
                bytes: bytes.load(Ordering::Relaxed),
                total_bytes,
            });
        };
        std::thread::scope(|scope| -> Result<()> {
            for _ in 0..WORKERS.min(todo.len()) {
                std::thread::Builder::new().stack_size(256 * 1024).spawn_scoped(scope, || loop {
                    if stop.cancelled() {
                        abort.cancel();
                    }
                    if abort.cancelled() {
                        break;
                    }
                    let Some(item) = todo.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    let on_bytes = |n: i64| {
                        bytes.fetch_add(n as u64, Ordering::Relaxed);
                        if stop.cancelled() {
                            abort.cancel();
                        }
                        report(false);
                    };
                    match self.file_with(&abort, item, &on_bytes) {
                        Ok(()) => {
                            files.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(e) => {
                            let mut f = failure.lock().unwrap();
                            if f.is_none() && !abort.cancelled() {
                                *f = Some(e);
                            }
                            abort.cancel();
                        }
                    }
                })?;
            }
            Ok(())
        })?;
        cancel.check()?;
        if let Some(e) = failure.into_inner().unwrap() {
            return Err(e);
        }
        report(true);
        Ok(())
    }
}

/// Whether a good copy is already on disk: size first, then SHA-1, else non-empty.
pub fn exists(item: &Item) -> bool {
    let Ok(m) = fs::metadata(&item.path) else { return false };
    if !m.is_file() || (item.size > 0 && m.len() != item.size) {
        return false;
    }
    if !item.sha1.is_empty() {
        return file_hash::<Sha1>(&item.path).is_some_and(|h| h.eq_ignore_ascii_case(&item.sha1));
    }
    m.len() > 0
}

pub fn verify_sha256(path: &Path, want: &str) -> Result<()> {
    match file_hash::<sha2::Sha256>(path) {
        Some(h) if h.eq_ignore_ascii_case(want) => Ok(()),
        _ => bail!("{}: SHA-256 mismatch", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{serve, temp};

    #[test]
    fn downloads_verify_and_skip() {
        let srv = serve(|_| (200, b"hello".to_vec()));
        let d = temp("dl");
        let c = Client::new();
        let item =
            Item { url: format!("{}/a", srv.url), path: d.join("a"), sha1: "aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d".into(), size: 5 };
        c.fetch(&Cancel::default(), std::slice::from_ref(&item), &|_| {}).unwrap();
        assert_eq!(std::fs::read(d.join("a")).unwrap(), b"hello");
        c.file(&Cancel::default(), &item).unwrap();
        assert_eq!(srv.hits(), 1, "good file downloaded again");

        let bad = Item { sha1: "0".repeat(40), path: d.join("b"), ..item };
        assert!(c.file(&Cancel::default(), &bad).is_err());
        assert!(!d.join("b").exists(), "corrupt file kept");
    }

    #[test]
    fn missing_file_is_not_retried() {
        let srv = serve(|_| (404, Vec::new()));
        let err = Client::new().get_bytes(&Cancel::default(), &srv.url).unwrap_err();
        assert_eq!(status_of(&err), Some(404));
        assert_eq!(srv.hits(), 1);
    }

    #[test]
    fn url_upgrade_and_encoding() {
        assert_eq!(fix_url("http://example.com/x"), "https://example.com/x");
        assert_eq!(fix_url("http://127.0.0.1:5/x"), "http://127.0.0.1:5/x");
        assert_eq!(encode("a b&c"), "a%20b%26c");
    }
}
