//! Instances: instances/<id>/{instance.json, minecraft/, natives/, icon.png}.

use crate::core::{copy_tree, read_json, write_json};
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

pub const MAX_ICON_BYTES: u64 = 512 << 10;

/// The "never" value used by existing instance files.
pub fn never() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(1, 1, 1, 0, 0, 0).unwrap()
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub loader: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub loader_version: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version_id: String,
    #[serde(rename = "memoryMB")]
    pub memory_mb: u32,
    #[serde(rename = "jvmArgs", skip_serializing_if = "String::is_empty")]
    pub jvm_args: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub java_path: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub username: String,
    pub width: u32,
    pub height: u32,
    /// Pioneers client; absent means off (older instances).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<bool>,
    /// GitHub repository ("owner/name") whose releases update this modpack.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub repo: String,
    /// Which pack of those releases, such as "modpackA-lite".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pack_name: String,
    /// The installed release and when it was published.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pack_tag: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pack_date: String,
    /// Another launcher's game folder this instance runs in place; empty for
    /// the instance's own folder.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub external_dir: String,
    /// That launcher, the instance's name there, and what it ran when last looked.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source_name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source_version: String,
    pub icon_rev: i64,
    pub created: DateTime<Utc>,
    pub last_played: DateTime<Utc>,
}

impl Default for Instance {
    fn default() -> Self {
        Instance {
            id: String::new(),
            name: String::new(),
            mc_version: String::new(),
            loader: String::new(),
            loader_version: String::new(),
            version_id: String::new(),
            memory_mb: 0,
            jvm_args: String::new(),
            java_path: String::new(),
            username: String::new(),
            width: 0,
            height: 0,
            client: None,
            repo: String::new(),
            pack_name: String::new(),
            pack_tag: String::new(),
            pack_date: String::new(),
            external_dir: String::new(),
            source: String::new(),
            source_name: String::new(),
            source_version: String::new(),
            icon_rev: 0,
            created: never(),
            last_played: never(),
        }
    }
}

impl Instance {
    /// Whether it runs in another launcher's folder.
    pub fn linked(&self) -> bool {
        !self.external_dir.is_empty()
    }

    pub fn use_client(&self) -> bool {
        self.client == Some(true)
    }

    pub fn validate(&mut self) -> Result<()> {
        self.name = self.name.trim().to_string();
        if self.name.is_empty() {
            bail!("name is required");
        }
        if self.name.chars().count() > 64 {
            bail!("name is too long (max 64 characters)");
        }
        if self.mc_version.is_empty() {
            bail!("a Minecraft version is required");
        }
        if !(256..=1 << 20).contains(&self.memory_mb) {
            bail!("memory must be between 256 MB and 1 TB");
        }
        if !self.username.is_empty() && !crate::mc::valid_username(&self.username) {
            bail!("username must be 1-16 letters, digits or underscores");
        }
        Ok(())
    }
}

fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') {
            s.push('-');
        }
    }
    let s: String = s.trim_matches('-').chars().take(40).collect();
    let s = s.trim_end_matches('-').to_string();
    if s.is_empty() {
        "instance".into()
    } else {
        s
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub struct Store {
    pub dir: PathBuf,
    lock: Mutex<()>,
}

impl Store {
    pub fn new(dir: PathBuf) -> Store {
        Store { dir, lock: Mutex::default() }
    }

    pub fn game_dir(&self, id: &str) -> PathBuf {
        match self.get(id) {
            Ok(i) if i.linked() => PathBuf::from(i.external_dir),
            _ => self.own_dir(id),
        }
    }
    /// The folder of the instance's own, which a linked one leaves empty.
    fn own_dir(&self, id: &str) -> PathBuf {
        self.dir.join(id).join("minecraft")
    }
    pub fn natives_dir(&self, id: &str) -> PathBuf {
        self.dir.join(id).join("natives")
    }
    pub fn icon_path(&self, id: &str) -> PathBuf {
        self.dir.join(id).join("icon.png")
    }
    fn meta(&self, id: &str) -> PathBuf {
        self.dir.join(id).join("instance.json")
    }

    pub fn get(&self, id: &str) -> Result<Instance> {
        if !valid_id(id) {
            bail!("no instance {id:?}");
        }
        let mut i: Instance = read_json(&self.meta(id)).map_err(|_| anyhow!("no instance {id:?}"))?;
        i.id = id.to_string();
        Ok(i)
    }

    /// By id, or by name ignoring case.
    pub fn find(&self, reference: &str) -> Result<Instance> {
        if let Ok(i) = self.get(reference) {
            return Ok(i);
        }
        self.list()
            .into_iter()
            .find(|i| i.name.eq_ignore_ascii_case(reference) || i.name.to_lowercase() == reference.to_lowercase())
            .ok_or_else(|| anyhow!("no instance {reference:?}"))
    }

    /// Most recently played first, then newest.
    pub fn list(&self) -> Vec<Instance> {
        let mut out: Vec<Instance> = fs::read_dir(&self.dir)
            .map(|d| d.flatten().filter_map(|e| self.get(&e.file_name().to_string_lossy()).ok()).collect())
            .unwrap_or_default();
        out.sort_by(|a, b| b.last_played.cmp(&a.last_played).then(b.created.cmp(&a.created)));
        out
    }

    pub fn save(&self, i: &Instance) -> Result<()> {
        write_json(&self.meta(&i.id), i)
    }

    fn free_id(&self, name: &str) -> Result<String> {
        let base = slug(name);
        let mut id = base.clone();
        for n in 2..1000 {
            match fs::create_dir(self.dir.join(&id)) {
                Ok(()) => return Ok(id),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => id = format!("{base}-{n}"),
                Err(e) => return Err(e.into()),
            }
        }
        bail!("too many instances named {name:?}")
    }

    pub fn create(&self, mut i: Instance) -> Result<Instance> {
        let _l = self.lock.lock().unwrap();
        i.validate()?;
        fs::create_dir_all(&self.dir)?;
        i.id = self.free_id(&i.name)?;
        i.created = Utc::now();
        if !i.linked() {
            fs::create_dir_all(self.own_dir(&i.id))?;
        }
        self.save(&i)?;
        Ok(i)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let _l = self.lock.lock().unwrap();
        self.get(id)?;
        fs::remove_dir_all(self.dir.join(id))?;
        Ok(())
    }

    pub fn duplicate(&self, id: &str, name: &str) -> Result<Instance> {
        let _l = self.lock.lock().unwrap();
        let src = self.get(id)?;
        let mut copy = src.clone();
        copy.name = name.to_string();
        copy.validate()?;
        copy.id = self.free_id(&copy.name)?;
        copy.created = Utc::now();
        copy.last_played = never();
        let mut total = 0;
        let (from, to) = (self.game_dir(id), self.own_dir(&copy.id));
        // A copy of a linked instance is one of our own: another launcher's
        // bookkeeping and any sign-ins stay where they are.
        if src.linked() {
            copy.external_dir.clear();
            copy.source.clear();
            copy.source_name.clear();
            copy.source_version.clear();
            fs::create_dir_all(&to)?;
            crate::import::copy_game(&from, &to, &crate::core::Cancel::default(), &|_| {})?;
        } else if from.exists() {
            copy_tree(&from, &to, &mut total, u64::MAX)?;
        } else {
            fs::create_dir_all(&to)?;
        }
        for (from, to) in [
            (self.icon_path(id), self.icon_path(&copy.id)),
            (self.dir.join(id).join("pack-files.json"), self.dir.join(&copy.id).join("pack-files.json")),
        ] {
            if from.is_file() {
                fs::copy(from, to)?;
            }
        }
        self.save(&copy)?;
        Ok(copy)
    }

    /// Sets (a PNG) or clears the instance icon.
    pub fn set_icon(&self, id: &str, png: Option<&[u8]>) -> Result<()> {
        let _l = self.lock.lock().unwrap();
        let mut i = self.get(id)?;
        match png {
            None => {
                let _ = fs::remove_file(self.icon_path(id));
                i.icon_rev = 0;
            }
            Some(b) => {
                if b.len() as u64 > MAX_ICON_BYTES {
                    bail!("icon is too large (max 512 KB)");
                }
                if !b.starts_with(b"\x89PNG\r\n\x1a\n") {
                    bail!("icon must be a PNG image");
                }
                fs::write(self.icon_path(id), b)?;
                i.icon_rev = Utc::now().timestamp_nanos_opt().unwrap_or(1);
            }
        }
        self.save(&i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(name: &str) -> Instance {
        Instance { name: name.into(), mc_version: "1.21.1".into(), memory_mb: 2048, ..Instance::default() }
    }

    #[test]
    fn create_find_duplicate_delete() {
        let s = Store::new(crate::testutil::temp("store"));
        let a = s.create(new("My Pack!")).unwrap();
        let b = s.create(new("my pack")).unwrap();
        assert_eq!((a.id.as_str(), b.id.as_str()), ("my-pack", "my-pack-2"));
        assert_eq!(s.find("MY PACK!").unwrap().id, "my-pack");
        fs::write(s.game_dir(&a.id).join("options.txt"), "x").unwrap();
        s.set_icon(&a.id, Some(b"\x89PNG\r\n\x1a\nrest")).unwrap();
        let c = s.duplicate(&a.id, "Copy").unwrap();
        assert!(s.game_dir(&c.id).join("options.txt").is_file() && s.icon_path(&c.id).is_file());
        s.delete(&a.id).unwrap();
        assert_eq!(s.list().len(), 2);
        assert!(s.get("../x").is_err());
        assert!(s.create(new("")).is_err());
        assert!(s.set_icon(&c.id, Some(b"GIF89a")).is_err());
    }

    #[test]
    fn reads_files_written_by_the_go_launcher() {
        let s = Store::new(crate::testutil::temp("gofmt"));
        fs::create_dir_all(s.dir.join("old")).unwrap();
        fs::write(
            s.dir.join("old/instance.json"),
            r#"{"id":"old","name":"Old","mcVersion":"1.8.9","memoryMB":1024,"jvmArgs":"-Xss1M","created":"2026-10-01T12:00:00.123456789Z","lastPlayed":"0001-01-01T00:00:00Z"}"#,
        )
        .unwrap();
        let i = s.get("old").unwrap();
        assert_eq!((i.mc_version.as_str(), i.memory_mb, i.jvm_args.as_str(), i.use_client()), ("1.8.9", 1024, "-Xss1M", false));
        assert_eq!(i.last_played, never());
        s.save(&i).unwrap();
        assert!(fs::read_to_string(s.dir.join("old/instance.json")).unwrap().contains("\"lastPlayed\": \"0001-01-01T00:00:00Z\""));
    }
}
