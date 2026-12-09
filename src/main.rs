//! Pioneers MC: a lightweight Minecraft launcher with a native window and a CLI.

mod client;
mod core;
mod dl;
mod eula;
mod gui;
mod import;
mod installer;
mod instance;
mod javart;
mod launcher;
mod loader;
mod mc;
mod pack;
mod preset;
mod sqlite;
mod task;
#[cfg(test)]
mod testutil;

use crate::core::{Cancel, Dirs, Endpoints};
use anyhow::{anyhow, bail, Result};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const USAGE: &str = "pioneers-mc - lightweight Minecraft launcher

Usage:
  pioneers-mc [--home DIR] <command>

Commands:
  ui                      open the launcher window (default)
  list                    list instances
  create <name> --mc VER [--loader fabric|forge|neoforge] [--loader-version V] [--memory MB] [--no-client]
  create <name> --repo URL [--pack NAME]    follow a GitHub modpack's releases
  launch <instance>       install if needed and start the game
  prepare <instance>      download everything without starting
  delete <instance>
  import <pack file> [--name N] [--repo URL --pack NAME]   Modrinth .mrpack or CurseForge .zip
  launchers               list instances of other launchers
  migrate <number> [--client]   copy one of those into this launcher
  link <number> [--client]      play one of those from its own folder
  mods list <instance>
  mods search <instance> <query> [--source modrinth|curseforge]
  mods add <instance> <project id> [--source modrinth|curseforge]
  preset list | delete <name>
  preset save <name> --from <instance> [--files a,b] [--keys]
  preset load <name> --to <instance>
  preset export <name> <file> | import <file>
  versions [--all]
  loaders <minecraft version>
  install [--dir D] [--accept-eula] [--no-shortcuts]
  uninstall [--dir D] [--purge]
  eula [--accept | --revoke]
  version

Data lives in $PIONEERS_HOME or the OS default.";

/// Positional arguments and `--flag [value]` pairs.
struct Args {
    words: Vec<String>,
    flags: Vec<(String, String)>,
}

const VALUE_FLAGS: [&str; 12] = ["mc", "loader", "loader-version", "memory", "name", "source", "from", "files", "to", "dir", "repo", "pack"];

impl Args {
    fn parse(raw: &[String]) -> Result<Args> {
        let mut a = Args { words: Vec::new(), flags: Vec::new() };
        let mut it = raw.iter();
        while let Some(x) = it.next() {
            match x.strip_prefix("--").or_else(|| x.strip_prefix('-').filter(|s| !s.is_empty())) {
                Some(flag) => {
                    if let Some((k, v)) = flag.split_once('=') {
                        a.flags.push((k.into(), v.into()));
                    } else if VALUE_FLAGS.contains(&flag) {
                        let v = it.next().ok_or_else(|| anyhow!("--{flag} needs a value"))?;
                        a.flags.push((flag.into(), v.clone()));
                    } else {
                        a.flags.push((flag.into(), String::new()));
                    }
                }
                None => a.words.push(x.clone()),
            }
        }
        Ok(a)
    }
    fn get(&self, flag: &str) -> &str {
        self.flags.iter().rev().find(|f| f.0 == flag).map_or("", |f| f.1.as_str())
    }
    fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f.0 == flag)
    }
    fn word(&self, n: usize, what: &str) -> Result<&str> {
        self.words.get(n).map(String::as_str).ok_or_else(|| anyhow!("missing {what}; see pioneers-mc help"))
    }
}

fn main() {
    let mut raw: Vec<String> = std::env::args().skip(1).collect();
    let mut home = crate::core::default_root();
    if let Some(i) = raw.iter().position(|a| a == "--home") {
        if i + 1 < raw.len() {
            home = PathBuf::from(raw.remove(i + 1));
            raw.remove(i);
        }
    }
    let cmd = if raw.is_empty() { "ui".to_string() } else { raw.remove(0) };
    if let Err(e) = run(home, &cmd, &raw) {
        eprintln!("error: {e:#}");
        if cmd == "ui" {
            gui::fatal(&format!("{e:#}"));
        }
        std::process::exit(1);
    }
}

fn run(home: PathBuf, cmd: &str, raw: &[String]) -> Result<()> {
    let a = Args::parse(raw)?;
    let options = |home: &PathBuf| installer::Options {
        dir: (!a.get("dir").is_empty()).then(|| PathBuf::from(a.get("dir"))),
        data_root: Dirs::new(home).root,
        accept_eula: a.has("accept-eula"),
        no_shortcuts: a.has("no-shortcuts"),
        purge: a.has("purge"),
        interactive: true,
    };
    match cmd {
        "help" | "-h" | "--help" => {
            println!("{USAGE}");
            return Ok(());
        }
        "version" | "--version" => {
            println!("pioneers-mc {}", crate::core::version());
            return Ok(());
        }
        // not in the help: prints the built-in client components as the list the mods repository publishes
        "client-manifest" => {
            println!("{}", client::manifest_json());
            return Ok(());
        }
        "install" => return installer::install(&options(&home)).map(|_| ()),
        "uninstall" => return installer::uninstall(&options(&home)),
        "eula" => {
            let root = Dirs::new(&home).root;
            if a.has("accept") {
                eula::accept(&root)?;
            } else if a.has("revoke") {
                eula::revoke(&root)?;
            } else {
                println!("{}", eula::text());
            }
            println!("Accepted: {}", eula::accepted(&root));
            return Ok(());
        }
        "ui" | "list" | "create" | "launch" | "prepare" | "delete" | "import" | "mods" | "preset" | "versions" | "loaders" | "launchers" | "migrate" | "link" => {}
        other => {
            eprintln!("unknown command {other:?}\n\n{USAGE}");
            std::process::exit(2);
        }
    }
    // The window asks for the EULA itself.
    if cmd != "ui" {
        installer::require_eula(&options(&home))?;
    }
    let l = launcher::Launcher::new(Dirs::new(&home), Endpoints::default())?;
    let cancel = Cancel::default();
    match cmd {
        "ui" => gui::run(l)?,
        "list" => {
            for i in l.store.list() {
                let loader = loader::display(&i.loader);
                println!("{:<24} {:<10} {:<9} {}", i.id, i.mc_version, loader, i.name);
            }
        }
        "create" if a.has("repo") => {
            let wanted = instance::Instance {
                name: a.word(0, "name")?.into(),
                pack_name: a.get("pack").into(),
                memory_mb: a.get("memory").parse().unwrap_or(0),
                client: Some(false),
                ..Default::default()
            };
            let (i, task) = l.new_from_repo(&cancel, a.get("repo"), wanted)?;
            println!("Created {}", i.id);
            follow(&task)?;
        }
        "create" => {
            let i = l.new_instance(
                &cancel,
                instance::Instance {
                    name: a.word(0, "name")?.into(),
                    mc_version: a.get("mc").into(),
                    loader: a.get("loader").into(),
                    loader_version: a.get("loader-version").into(),
                    memory_mb: a.get("memory").parse().unwrap_or(0),
                    client: Some(!a.has("no-client")),
                    ..Default::default()
                },
            )?;
            println!("Created {}", i.id);
        }
        "launch" | "prepare" => {
            let (task, started) = l.start(a.word(0, "instance")?, cmd == "launch")?;
            if !started {
                bail!("that instance is already busy");
            }
            follow(&task)?;
        }
        "delete" => {
            let i = l.store.find(a.word(0, "instance")?)?;
            l.delete(&i.id)?;
            println!("Deleted {}", i.id);
        }
        "import" => {
            let (i, task) = l.import_pack(&cancel, a.word(0, "pack file")?.as_ref(), a.get("name"), a.get("repo"), a.get("pack"))?;
            println!("Created {}", i.id);
            follow(&task)?;
        }
        "launchers" => {
            for (n, f) in import::find(&import::Places::host()).iter().enumerate() {
                println!("{:>3}  {:<17} {:<10} {:<9} {}", n + 1, f.source, f.mc, loader::display(&f.loader), f.name);
            }
        }
        "migrate" => {
            let found = import::find(&import::Places::host());
            let n: usize = a.word(0, "number from the launchers list")?.parse()?;
            let f = n.checked_sub(1).and_then(|n| found.get(n)).ok_or_else(|| anyhow!("no instance number {n}"))?;
            let (i, task) = l.migrate(&cancel, f, a.has("client"))?;
            println!("Created {}", i.id);
            follow(&task)?;
        }
        "link" => {
            let found = import::find(&import::Places::host());
            let n: usize = a.word(0, "number from the launchers list")?.parse()?;
            let f = n.checked_sub(1).and_then(|n| found.get(n)).ok_or_else(|| anyhow!("no instance number {n}"))?;
            let i = l.link(&cancel, f, a.has("client"))?;
            println!("Added {} (runs in {})", i.id, i.external_dir);
        }
        "mods" => {
            let sub = a.word(0, "subcommand (list, search, add)")?;
            let i = l.store.find(a.word(1, "instance")?)?;
            match sub {
                "list" => {
                    for m in l.list_mods(&i.id) {
                        println!("{}{}", m.name, if m.disabled { "  (disabled)" } else { "" });
                    }
                }
                "search" => {
                    for h in l.search_mods(&cancel, a.get("source"), &a.words[2..].join(" "), &i.mc_version, &i.loader)? {
                        println!("{:<12} {} - {}", h.id, h.title, h.description);
                    }
                }
                "add" => {
                    l.add_mod(&cancel, &i.id, a.get("source"), a.word(2, "project id")?, &Console)?;
                }
                other => bail!("unknown mods command {other:?}"),
            }
        }
        "preset" => match a.word(0, "subcommand (list, save, load, delete, export, import)")? {
            "export" => preset::export(&l.presets_dir(), a.word(1, "preset name")?, a.word(2, "file")?.as_ref())?,
            "import" => println!("Imported {}", preset::import(&l.presets_dir(), a.word(1, "file")?.as_ref())?.name),
            "list" => {
                for p in preset::list(&l.presets_dir()) {
                    println!("{}: {}", p.name, p.items.iter().map(|i| i.label()).collect::<Vec<_>>().join(", "));
                }
            }
            "save" => {
                let from = l.store.find(a.get("from"))?;
                let mut items: Vec<preset::Item> =
                    a.get("files").split(',').filter(|s| !s.is_empty()).map(|s| preset::Item::new(s.trim(), preset::COPY)).collect();
                if a.has("keys") {
                    items.push(preset::Item::new("options.txt", preset::KEYS));
                }
                if items.is_empty() {
                    items = preset::common(&l.store.game_dir(&from.id)).into_iter().filter(|i| i.mode == preset::KEYS).collect();
                }
                let p = l.save_preset(a.word(1, "preset name")?, &from.id, &items)?;
                println!("Saved {}", p.name);
            }
            "load" => {
                let (applied, backup) = l.apply_preset(a.word(1, "preset name")?, a.get("to"))?;
                println!("Applied {}\nBackup: {}", applied.join(", "), backup.display());
            }
            "delete" => preset::delete(&l.presets_dir(), a.word(1, "preset name")?)?,
            other => bail!("unknown preset command {other:?}"),
        },
        "versions" => {
            for v in l.versions(&cancel, a.has("all"))? {
                println!("{} {}", v.id, v.kind);
            }
        }
        "loaders" => {
            for (kind, result) in l.loader_options(&cancel, a.word(0, "minecraft version")?) {
                match result {
                    Ok(list) if list.is_empty() => println!("{}: none", loader::display(kind)),
                    Ok(list) => {
                        let first: Vec<String> =
                            list.iter().take(5).map(|v| format!("{}{}", v.version, if v.recommended { "*" } else { "" })).collect();
                        println!("{}: {}", loader::display(kind), first.join(", "));
                    }
                    Err(e) => println!("{}: {e:#}", loader::display(kind)),
                }
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

/// Prints to the terminal (for `mods add`).
struct Console;
impl task::Reporter for Console {
    fn stage(&self, name: &str) {
        println!("== {name}");
    }
    fn frac(&self, _: f64) {}
    fn log(&self, line: String) {
        println!("{line}");
    }
}

/// Prints a task's progress until it finishes. Ctrl+C ends the launcher, which
/// leaves a running game alone.
fn follow(t: &Arc<task::Task>) -> Result<()> {
    let (mut next, mut stage) = (0, String::new());
    loop {
        let s = t.snapshot(next);
        next = s.next;
        if s.stage != stage {
            stage = s.stage;
            println!("== {stage}");
        }
        for line in s.lines {
            println!("{line}");
        }
        match s.state {
            task::State::Done => return Ok(()),
            task::State::Failed => bail!(s.error.unwrap_or_default()),
            _ => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}
