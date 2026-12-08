use super::*;
use crate::core::Dirs;
use crate::testutil::{serve, temp};
use sha1::{Digest, Sha1};
use std::io::Write;

fn sum(b: &[u8]) -> String {
    crate::core::hex(&Sha1::digest(b))
}

#[test]
fn split_args_honours_quotes() {
    assert_eq!(split_args(r#" -Xss1M  "-Da=b c" '-Dd="e"' "" "#), ["-Xss1M", "-Da=b c", "-Dd=\"e\"", ""]);
}

#[test]
fn mod_files_toggle_and_stay_inside() {
    let l = Launcher::new(Dirs::new(temp("modfiles")), Endpoints::default()).unwrap();
    let mods = l.store.game_dir("a").join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("B.jar"), "x").unwrap();
    std::fs::write(mods.join("a.jar"), "x").unwrap();
    std::fs::write(mods.join("notes.txt"), "x").unwrap();
    assert_eq!(l.list_mods("a").iter().map(|m| m.name.clone()).collect::<Vec<_>>(), ["a.jar", "B.jar"]);
    l.set_mod_enabled("a", "a.jar", false).unwrap();
    assert!(l.list_mods("a")[0].disabled);
    l.set_mod_enabled("a", "a.jar.disabled", true).unwrap();
    l.remove_mod("a", "a.jar").unwrap();
    assert!(l.remove_mod("a", "../../x").is_err());
    assert_eq!(l.list_mods("a").len(), 1);
}

/// A whole prepare against a local server: manifest, jar, libraries, assets
/// and the resulting command line.
#[test]
fn prepares_a_vanilla_instance_from_a_mock() {
    let base = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let b2 = base.clone();
    let asset = b"asset".to_vec();
    let index = format!(r#"{{"virtual":true,"objects":{{"lang/en.txt":{{"hash":"{}","size":5}}}}}}"#, sum(&asset));
    let index2 = index.clone();
    let srv = serve(move |path| {
        let url = b2.lock().unwrap().clone();
        let version = format!(
            r#"{{"id":"1.0","type":"release","mainClass":"Main","assets":"legacy",
            "minecraftArguments":"--username ${{auth_player_name}} --assets ${{game_assets}}",
            "downloads":{{"client":{{"url":"{url}/client.jar","sha1":"{}","size":3}}}},
            "assetIndex":{{"id":"legacy","url":"{url}/index.json","sha1":"{}","size":{}}},
            "libraries":[{{"name":"g:a:1","downloads":{{"artifact":{{"url":"{url}/lib.jar","sha1":"{}","size":3}}}}}}]}}"#,
            sum(b"jar"),
            sum(index2.as_bytes()),
            index2.len(),
            sum(b"lib")
        );
        let body = match path {
            "/manifest.json" => format!(r#"{{"versions":[{{"id":"1.0","type":"release","url":"{url}/1.0.json"}}]}}"#).into_bytes(),
            "/1.0.json" => version.into_bytes(),
            "/client.jar" => b"jar".to_vec(),
            "/lib.jar" => b"lib".to_vec(),
            "/index.json" => index2.clone().into_bytes(),
            _ => asset.clone(),
        };
        (200, body)
    });
    *base.lock().unwrap() = srv.url.clone();
    let ep = Endpoints {
        version_manifest: format!("{}/manifest.json", srv.url),
        assets_base: format!("{}/a/", srv.url),
        ..Endpoints::default()
    };
    let l = Launcher::new(Dirs::new(temp("prepare")), ep).unwrap();
    let java = l.dirs.root.join("java-fake");
    std::fs::File::create(&java).unwrap().write_all(b"x").unwrap();
    let c = Cancel::default();
    let mut i = l
        .new_instance(
            &c,
            Instance {
                name: "T".into(),
                mc_version: "1.0".into(),
                java_path: java.to_string_lossy().into(),
                width: 800,
                height: 600,
                ..Instance::default()
            },
        )
        .unwrap();
    assert_eq!((i.client, i.memory_mb), (Some(true), 2048));
    struct Quiet;
    impl Reporter for Quiet {
        fn stage(&self, _: &str) {}
        fn frac(&self, _: f64) {}
        fn log(&self, _: String) {}
    }
    let plan = l.prepare(&c, &mut i, &Quiet).unwrap();
    assert_eq!(plan.java, java);
    assert_eq!(plan.args[0], "-Xmx2048M");
    let main = plan.args.iter().position(|a| a == "Main").unwrap();
    assert_eq!(plan.args[main + 1..main + 3], ["--username", "Player"]);
    assert!(plan.args.ends_with(&["--width".into(), "800".into(), "--height".into(), "600".into()]));
    assert!(l.dirs.assets.join("virtual/legacy/lang/en.txt").is_file());
    assert!(plan.args.iter().any(|a| a.contains("lib") || a.contains("a-1.jar")));
    assert!(l.new_instance(&c, Instance { name: "x".into(), mc_version: "9.9".into(), ..Instance::default() }).is_err());
}

/// An instance following a repository: full pack first, then a patch, then
/// GitHub being unreachable.
#[test]
fn a_github_pack_installs_patches_and_survives_failures() {
    let zip_of = |files: &[(&str, &str)]| {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    };
    let full = zip_of(&[("mods/a.jar", "a1"), ("mods/b.jar", "b1"), ("config/c.txt", "c1")]);
    let patch = zip_of(&[("removed.txt", "mods/b.jar"), ("mods/d.jar", "d2")]);
    let state = Arc::new(std::sync::atomic::AtomicUsize::new(1));
    let base = Arc::new(Mutex::new(String::new()));
    let (s2, b2) = (state.clone(), base.clone());
    let srv = serve(move |path| {
        let url = b2.lock().unwrap().clone();
        let stage = s2.load(std::sync::atomic::Ordering::SeqCst);
        let release = |tag: &str, day: u32, name: &str, size: usize| {
            format!(
                r#"{{"tag_name":"{tag}","published_at":"2026-01-0{day}T00:00:00Z","assets":[{{"name":"{name}","size":{size},"browser_download_url":"{url}/{name}"}}]}}"#
            )
        };
        match path {
            "/pack-1.zip" => (200, full.clone()),
            "/pack-2-patch.zip" => (200, patch.clone()),
            _ if path.starts_with("/repos/me/p/releases") && stage < 3 => {
                let mut list = vec![release("v1", 1, "pack-1.zip", full.len())];
                if stage == 2 {
                    list.push(release("v2", 2, "pack-2-patch.zip", patch.len()));
                }
                (200, format!("[{}]", list.join(",")).into_bytes())
            }
            _ => (404, Vec::new()),
        }
    });
    *base.lock().unwrap() = srv.url.clone();
    let l = Launcher::new(Dirs::new(temp("github")), Endpoints { github_api: srv.url.clone(), ..Endpoints::default() }).unwrap();
    let mut i = l.store.create(Instance { name: "G".into(), mc_version: "1.0".into(), repo: "me/p".into(), memory_mb: 1024, ..Instance::default() }).unwrap();
    struct Quiet;
    impl Reporter for Quiet {
        fn stage(&self, _: &str) {}
        fn frac(&self, _: f64) {}
        fn log(&self, _: String) {}
    }
    let game = l.store.game_dir(&i.id);
    let c = Cancel::default();
    l.update_pack(&c, &mut i, &Quiet).unwrap();
    assert_eq!((i.pack_name.as_str(), i.pack_tag.as_str()), ("pack", "v1"));
    assert_eq!(std::fs::read_to_string(game.join("mods/b.jar")).unwrap(), "b1");
    std::fs::write(game.join("mods/mine.jar"), "mine").unwrap();

    state.store(2, std::sync::atomic::Ordering::SeqCst);
    l.update_pack(&c, &mut i, &Quiet).unwrap();
    assert_eq!(l.store.get(&i.id).unwrap().pack_tag, "v2");
    let mods: Vec<String> = l.list_mods(&i.id).into_iter().map(|m| m.name).collect();
    assert_eq!(mods, ["a.jar", "d.jar", "mine.jar"]);

    // Unreachable: the installed pack stays and starting goes on.
    state.store(3, std::sync::atomic::Ordering::SeqCst);
    l.update_pack(&c, &mut i, &Quiet).unwrap();
    assert_eq!(i.pack_tag, "v2");
}
