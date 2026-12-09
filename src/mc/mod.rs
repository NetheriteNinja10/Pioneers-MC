//! Minecraft version metadata: rules, profiles, libraries, assets.

pub mod library;
pub mod manifest;
pub mod rules;
pub mod version;

#[cfg(test)]
mod tests;

pub use rules::Env;

/// Versions offered by default; others are untested.
pub const SUPPORTED: [&str; 7] = ["26.4", "26.3", "1.21.11", "1.21.1", "1.12.2", "1.8.9", "b1.7.3"];

pub fn valid_username(n: &str) -> bool {
    (1..=16).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The name-based (v3) UUID Minecraft derives for offline players, no dashes.
pub fn offline_uuid(name: &str) -> String {
    use md5::{Digest, Md5};
    let mut h = Md5::digest(format!("OfflinePlayer:{name}").as_bytes());
    h[6] = (h[6] & 0x0f) | 0x30;
    h[8] = (h[8] & 0x3f) | 0x80;
    crate::core::hex(&h)
}
