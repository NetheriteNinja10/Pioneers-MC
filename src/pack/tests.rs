use super::*;
use crate::testutil::{serve, temp};
use sha1::{Digest, Sha1};
use std::io::Write;
use std::sync::Mutex;

#[derive(Default)]
struct Rep(Mutex<Vec<String>>);
impl Reporter for Rep {
    fn stage(&self, _: &str) {}
    fn frac(&self, _: f64) {}
    fn log(&self, l: String) {
        self.0.lock().unwrap().push(l);
    }
}

fn sum(b: &[u8]) -> String {
    crate::core::hex(&Sha1::digest(b))
}

fn zipfile(files: &[(&str, &str)]) -> PathBuf {
    let path = temp("zip").join("p.zip");
    let mut z = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    for (name, content) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(content.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    path
}

fn client(url: &str, key: &str, hosts: &[&str]) -> Client {
    Client {
        http: dl::Client::new(),
        modrinth_api: url.into(),
        curse_api: url.into(),
        curse_key: key.into(),
        allowed_hosts: hosts.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn modrinth_pack_installs_and_checks_hosts() {
    let srv = serve(|_| (200, b"jar-bytes".to_vec()));
    let index = format!(
        r#"{{"name":"Test Pack","dependencies":{{"minecraft":"1.20.1","fabric-loader":"0.15.7"}},"files":[
        {{"path":"mods/a.jar","hashes":{{"sha1":"{}"}},"downloads":["{}/a"],"fileSize":9}},
        {{"path":"mods/server.jar","env":{{"client":"unsupported"}},"downloads":["{}/b"]}}]}}"#,
        sum(b"jar-bytes"),
        srv.url,
        srv.url
    );
    let z = zipfile(&[("modrinth.index.json", &index), ("overrides/config/x.toml", "a=1"), ("client-overrides/options.txt", "fov:1")]);
    let p = open(&z).unwrap();
    assert_eq!(
        (p.name.as_str(), p.mc.as_str(), p.loader.as_str(), p.loader_version.as_str(), p.files.len()),
        ("Test Pack", "1.20.1", "fabric", "0.15.7", 1)
    );
    let (c, game) = (Cancel::default(), temp("game"));
    p.install(&client("", "", &["127.0.0.1"]), &c, &game, &Rep::default()).unwrap();
    for f in ["mods/a.jar", "config/x.toml", "options.txt"] {
        assert!(game.join(f).is_file(), "{f} missing");
    }
    // The default list refuses the local mock.
    assert!(p.install(&client("", "", &[]), &c, &temp("game2"), &Rep::default()).is_err());
}

#[test]
fn traversal_is_rejected() {
    let bad = r#"{"name":"x","dependencies":{"minecraft":"1.20.1"},"files":[{"path":"../../evil.jar","downloads":["https://cdn.modrinth.com/x"]}]}"#;
    assert!(open(&zipfile(&[("modrinth.index.json", bad)])).is_err());
    let ok = r#"{"name":"x","dependencies":{"minecraft":"1.20.1"},"files":[]}"#;
    let p = open(&zipfile(&[("modrinth.index.json", ok), ("overrides/../../evil.txt", "x")])).unwrap();
    assert!(p.install(&client("", "", &[]), &Cancel::default(), &temp("t"), &Rep::default()).is_err());
    assert_eq!(host_of("https://github.com.evil.com/x"), "github.com.evil.com");
    assert_eq!(host_of("https://github.com@evil.com/x"), "evil.com");
}

#[test]
fn curse_pack_reports_blocked_files_and_needs_a_key() {
    let base = std::sync::Arc::new(Mutex::new(String::new()));
    let b2 = base.clone();
    let srv = serve(move |path| {
        if path == "/v1/mods/files" {
            let body = serde_json::json!({"data":[
                {"modId":1,"fileName":"m.jar","downloadUrl":format!("{}/dl", b2.lock().unwrap()),"fileLength":5,"hashes":[{"value":sum(b"cfjar"),"algo":1}]},
                {"modId":9,"fileName":"blocked.jar","downloadUrl":null}]});
            (200, body.to_string().into_bytes())
        } else {
            (200, b"cfjar".to_vec())
        }
    });
    *base.lock().unwrap() = srv.url.clone();
    let manifest = r#"{"name":"CF","overrides":"overrides","minecraft":{"version":"1.20.1","modLoaders":[{"id":"forge-47.1.0","primary":true}]},"files":[{"projectID":1,"fileID":2},{"projectID":9,"fileID":3}]}"#;
    let p = open(&zipfile(&[("manifest.json", manifest), ("overrides/options.txt", "x")])).unwrap();
    assert_eq!((p.loader.as_str(), p.loader_version.as_str(), p.curse.len()), ("forge", "47.1.0", 2));
    let (game, rep) = (temp("cf"), Rep::default());
    p.install(&client(&srv.url, "k", &[]), &Cancel::default(), &game, &rep).unwrap();
    assert!(game.join("mods/m.jar").is_file());
    assert!(rep.0.lock().unwrap().join("\n").contains("SKIPPED blocked.jar"));
    let err = p.install(&client(&srv.url, "", &[]), &Cancel::default(), &temp("cf2"), &Rep::default()).unwrap_err();
    assert_eq!(err.to_string(), NO_CURSE_KEY);
}

#[test]
fn modrinth_install_follows_required_dependencies() {
    let base = std::sync::Arc::new(Mutex::new(String::new()));
    let b2 = base.clone();
    let srv = serve(move |path| {
        let version = |file: &str, deps: Value| {
            serde_json::json!([{"version_type":"release","dependencies":deps,"files":[
                {"url":format!("{}/f/{file}", b2.lock().unwrap()),"filename":file,"primary":true,"size":1,"hashes":{"sha1":sum(b"m")}}]}])
            .to_string()
            .into_bytes()
        };
        if path.starts_with("/v2/project/main/version") {
            (
                200,
                version(
                    "main.jar",
                    serde_json::json!([{"project_id":"lib","dependency_type":"required"},{"project_id":"opt","dependency_type":"optional"}]),
                ),
            )
        } else if path.starts_with("/v2/project/lib/version") {
            (200, version("lib.jar", serde_json::json!([])))
        } else {
            (200, b"m".to_vec())
        }
    });
    *base.lock().unwrap() = srv.url.clone();
    let (c, d) = (client(&srv.url, "", &[]), temp("mods"));
    let got = c.install_modrinth(&Cancel::default(), "main", "1.21.1", "fabric", &d, &Rep::default()).unwrap();
    assert_eq!(got, ["main.jar", "lib.jar"]);
    assert!(c.install_modrinth(&Cancel::default(), "main", "1.21.1", "", &d, &Rep::default()).is_err());
}
