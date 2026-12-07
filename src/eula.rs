//! The embedded EULA text and whether the user accepted it.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

const RAW: &str = include_str!("../eula/EULA.txt");

/// The text with LF line endings, so a Windows checkout hashes the same.
pub fn text() -> String {
    RAW.replace("\r\n", "\n")
}

/// Changing the text invalidates every earlier acceptance.
fn hash() -> String {
    crate::core::hex(&Sha256::digest(text().as_bytes()))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    accepted: bool,
    hash: String,
    accepted_at: String,
}

pub fn accepted(root: &Path) -> bool {
    crate::core::read_json::<Record>(&root.join("eula.json")).is_ok_and(|r| r.accepted && r.hash == hash())
}

pub fn accept(root: &Path) -> Result<()> {
    let r = Record { accepted: true, hash: hash(), accepted_at: chrono::Utc::now().to_rfc3339() };
    crate::core::write_json(&root.join("eula.json"), &r)
}

pub fn revoke(root: &Path) -> Result<()> {
    match std::fs::remove_file(root.join("eula.json")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn acceptance_round_trip() {
        let d = crate::testutil::temp("eula");
        assert!(!super::accepted(&d));
        super::accept(&d).unwrap();
        assert!(super::accepted(&d));
        super::revoke(&d).unwrap();
        assert!(!super::accepted(&d));
    }
}
