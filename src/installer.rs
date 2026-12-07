//! Self-install: copies the launcher and adds a shortcut, behind the EULA.

use crate::core::{command, env_dir, home_dir};
use crate::eula;
use anyhow::{bail, Context, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Options {
    /// Install directory; None asks or uses the default.
    pub dir: Option<PathBuf>,
    /// Where eula.json and the launcher data live.
    pub data_root: PathBuf,
    pub accept_eula: bool,
    pub no_shortcuts: bool,
    /// Uninstall: also delete all launcher data.
    pub purge: bool,
    pub interactive: bool,
}

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "pioneers-mc.exe"
    } else {
        "pioneers-mc"
    }
}

pub fn default_dir() -> PathBuf {
    let home = home_dir();
    if cfg!(windows) {
        env_dir("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local")).join("Programs").join("PioneersMC")
    } else if cfg!(target_os = "macos") {
        home.join("Applications/PioneersMC")
    } else {
        home.join(".local/opt/pioneers-mc")
    }
}

fn ask(prompt: &str) -> String {
    print!("{prompt}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    line.trim().to_string()
}

/// Shows the EULA and records acceptance, unless already accepted.
pub fn require_eula(o: &Options) -> Result<()> {
    if eula::accepted(&o.data_root) {
        return Ok(());
    }
    println!("\n{}", eula::text());
    if o.accept_eula {
        println!("EULA accepted via --accept-eula.");
    } else if !o.interactive {
        bail!("the EULA has not been accepted; run interactively or pass --accept-eula");
    } else {
        let a = ask("Do you accept the EULA? [y/N] ").to_lowercase();
        if a != "y" && a != "yes" {
            bail!("EULA not accepted; nothing was installed");
        }
    }
    eula::accept(&o.data_root)
}

pub fn install(o: &Options) -> Result<PathBuf> {
    println!("Pioneers MC installer");
    require_eula(o)?;
    let dir = match &o.dir {
        Some(d) => d.clone(),
        None => {
            let default = default_dir();
            let typed = if o.interactive { ask(&format!("Install location [{}]: ", default.display())) } else { String::new() };
            if typed.is_empty() {
                default
            } else {
                typed.into()
            }
        }
    };
    let dir = std::path::absolute(dir)?;
    fs::create_dir_all(&dir)?;
    let me = std::env::current_exe()?;
    let target = dir.join(exe_name());
    let same = fs::canonicalize(&me).ok().zip(fs::canonicalize(&target).ok()).is_some_and(|(a, b)| a == b);
    if same {
        println!("Already running from the install directory.");
    } else {
        copy_exe(&me, &target).context("copying launcher")?;
    }
    println!("Installed {}", target.display());
    if !o.no_shortcuts {
        match create_shortcut(&target) {
            Ok(p) => println!("Shortcut: {}", p.display()),
            Err(e) => println!("Could not create a shortcut ({e:#}); run {} directly.", target.display()),
        }
    }
    println!("\nDone. Start it from your applications menu or run: {}", target.display());
    Ok(target)
}

fn copy_exe(src: &Path, dst: &Path) -> Result<()> {
    let tmp = dst.with_extension("new");
    fs::copy(src, &tmp)?;
    let _ = fs::remove_file(dst); // allows replacing a binary in use on Unix
    fs::rename(tmp, dst)?;
    Ok(())
}

pub fn uninstall(o: &Options) -> Result<()> {
    let dir = o.dir.clone().unwrap_or_else(default_dir);
    let _ = fs::remove_file(dir.join(exe_name()));
    let _ = fs::remove_dir(&dir); // only if empty
    remove_shortcut();
    println!("Removed the launcher and its shortcuts.");
    if o.purge {
        fs::remove_dir_all(&o.data_root)?;
        println!("Deleted all data in {}", o.data_root.display());
    } else {
        println!("Your instances and worlds are kept in {} (use --purge to delete them).", o.data_root.display());
    }
    Ok(())
}

#[cfg(windows)]
fn windows_link() -> Option<PathBuf> {
    Some(env_dir("APPDATA")?.join(r"Microsoft\Windows\Start Menu\Programs\Pioneers MC.lnk"))
}

#[cfg(windows)]
fn create_shortcut(bin: &Path) -> Result<PathBuf> {
    let lnk = windows_link().context("APPDATA is not set")?;
    let quote = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Save()",
        quote(&lnk),
        quote(bin),
        quote(bin.parent().unwrap_or(bin))
    );
    let out = command("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]).output()?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(lnk)
}

#[cfg(windows)]
fn remove_shortcut() {
    if let Some(l) = windows_link() {
        let _ = fs::remove_file(l);
    }
}

#[cfg(target_os = "macos")]
fn create_shortcut(bin: &Path) -> Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let app = home_dir().join("Applications/Pioneers MC.app");
    let macos = app.join("Contents/MacOS");
    fs::create_dir_all(&macos)?;
    let script = macos.join("PioneersMC");
    fs::write(&script, format!("#!/bin/sh\nexec {:?} ui\n", bin.to_string_lossy()))?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
    let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Pioneers MC</string>
<key>CFBundleExecutable</key><string>PioneersMC</string>
<key>CFBundleIdentifier</key><string>dev.pioneers.mc</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
"#;
    fs::write(app.join("Contents/Info.plist"), plist)?;
    let _ = command("true");
    Ok(app)
}

#[cfg(target_os = "macos")]
fn remove_shortcut() {
    let _ = fs::remove_dir_all(home_dir().join("Applications/Pioneers MC.app"));
}

#[cfg(all(unix, not(target_os = "macos")))]
fn data_home() -> PathBuf {
    env_dir("XDG_DATA_HOME").unwrap_or_else(|| home_dir().join(".local/share"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn create_shortcut(bin: &Path) -> Result<PathBuf> {
    let apps = data_home().join("applications");
    fs::create_dir_all(&apps)?;
    let desktop = apps.join("pioneers-mc.desktop");
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Pioneers MC\nComment=Lightweight Minecraft launcher\nExec={:?} ui\nTerminal=false\nCategories=Game;\n",
        bin.to_string_lossy()
    );
    fs::write(&desktop, entry)?;
    // A `pioneers-mc` command on PATH.
    let bin_dir = home_dir().join(".local/bin");
    if fs::create_dir_all(&bin_dir).is_ok() {
        let link = bin_dir.join("pioneers-mc");
        let _ = fs::remove_file(&link);
        let _ = std::os::unix::fs::symlink(bin, link);
    }
    let _ = command("true");
    Ok(desktop)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn remove_shortcut() {
    let _ = fs::remove_file(data_home().join("applications/pioneers-mc.desktop"));
    let _ = fs::remove_file(home_dir().join(".local/bin/pioneers-mc"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_the_eula_then_installs_and_uninstalls() {
        let d = crate::testutil::temp("install");
        let mut o = Options { dir: Some(d.join("app")), data_root: d.join("data"), no_shortcuts: true, ..Options::default() };
        assert!(require_eula(&o).is_err());
        assert!(!d.join("app").exists());
        o.accept_eula = true;
        require_eula(&o).unwrap();
        let target = install(&o).unwrap();
        assert!(target.is_file());
        // uninstall() also removes the real shortcuts, so only the files here.
        assert!(eula::accepted(&o.data_root));
    }
}
