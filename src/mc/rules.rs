//! OS/feature rules and `${placeholder}` expansion.

use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct OsRule {
    pub name: String,
    pub arch: String,
    pub version: String,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Rule {
    pub action: String,
    pub os: Option<OsRule>,
    pub features: HashMap<String, bool>,
}

#[derive(Clone, Default)]
pub struct Env {
    pub os: String,
    pub arch: String,
    pub os_version: String,
    pub features: HashMap<String, bool>,
}

impl Env {
    pub fn host() -> Env {
        let (os, os_version) = match std::env::consts::OS {
            "windows" => ("windows", "10.0"),
            "macos" => ("osx", ""),
            _ => ("linux", ""),
        };
        let arch = match std::env::consts::ARCH {
            "x86" => "x86",
            "aarch64" => "arm64",
            _ => "x86_64",
        };
        Env { os: os.into(), arch: arch.into(), os_version: os_version.into(), features: HashMap::new() }
    }
}

fn matches(r: &Rule, e: &Env) -> bool {
    if let Some(os) = &r.os {
        if !os.name.is_empty() && os.name != e.os {
            return false;
        }
        if !os.arch.is_empty() && os.arch != e.arch {
            return false;
        }
        if !os.version.is_empty() && !regex_lite::Regex::new(&os.version).is_ok_and(|re| re.is_match(&e.os_version)) {
            return false;
        }
    }
    r.features.iter().all(|(k, v)| e.features.get(k).copied().unwrap_or(false) == *v)
}

/// No rules means allowed; otherwise the last matching rule decides.
pub fn allowed(rules: &[Rule], e: &Env) -> bool {
    if rules.is_empty() {
        return true;
    }
    let mut ok = false;
    for r in rules {
        if matches(r, e) {
            ok = r.action == "allow";
        }
    }
    ok
}

#[derive(Deserialize, Clone)]
#[serde(untagged)]
pub enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

/// One argument: a plain string, or values guarded by rules.
#[derive(Deserialize, Clone)]
#[serde(untagged)]
pub enum Arg {
    Plain(String),
    Ruled {
        #[serde(default)]
        rules: Vec<Rule>,
        value: OneOrMany,
    },
}

/// Replaces known `${key}` placeholders; unknown ones stay as they are.
pub fn substitute(s: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("${") {
        let Some(j) = rest[i..].find('}') else { break };
        out.push_str(&rest[..i]);
        let key = &rest[i + 2..i + j];
        match vars.get(key) {
            Some(v) => out.push_str(v),
            None => out.push_str(&rest[i..=i + j]),
        }
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out
}

pub fn expand(args: &[Arg], e: &Env, vars: &HashMap<&str, String>) -> Vec<String> {
    let mut out = Vec::new();
    for a in args {
        match a {
            Arg::Plain(s) => out.push(substitute(s, vars)),
            Arg::Ruled { rules, value } => {
                if !allowed(rules, e) {
                    continue;
                }
                match value {
                    OneOrMany::One(s) => out.push(substitute(s, vars)),
                    OneOrMany::Many(v) => out.extend(v.iter().map(|s| substitute(s, vars))),
                }
            }
        }
    }
    out
}
