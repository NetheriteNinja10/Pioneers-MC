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
