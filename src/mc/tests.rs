use super::rules::{allowed, substitute, Env, Rule};
use super::version::load_resolved;
use std::collections::HashMap;

fn env(os: &str) -> Env {
    Env { os: os.into(), arch: "x86_64".into(), ..Env::default() }
}

#[test]
fn rules_last_match_wins() {
    let rules: Vec<Rule> = serde_json::from_str(r#"[{"action":"allow"},{"action":"disallow","os":{"name":"osx"}}]"#).unwrap();
    assert!(allowed(&rules, &env("linux")));
    assert!(!allowed(&rules, &env("osx")));
    let feature: Vec<Rule> = serde_json::from_str(r#"[{"action":"allow","features":{"is_demo_user":true}}]"#).unwrap();
    assert!(!allowed(&feature, &env("linux")));
}

#[test]
fn substitute_leaves_unknown_placeholders() {
    let vars = HashMap::from([("a", "1".to_string())]);
    assert_eq!(substitute("x=${a} y=${b} ${", &vars), "x=1 y=${b} ${");
}

#[test]
fn offline_uuid_matches_minecraft() {
    assert_eq!(super::offline_uuid("Notch"), "b50ad385829d3141a2167e7d7539ba7f");
    assert!(super::valid_username("Player_1"));
    assert!(!super::valid_username("bad name"));
}

fn write(dir: &std::path::Path, id: &str, json: &str) {
    std::fs::create_dir_all(dir.join(id)).unwrap();
    std::fs::write(dir.join(id).join(format!("{id}.json")), json).unwrap();
}

#[test]
fn inheritance_and_library_resolution() {
    let d = crate::testutil::temp("versions");
    write(
        &d,
        "1.0",
        r#"{"id":"1.0","type":"release","mainClass":"Vanilla","javaVersion":{"majorVersion":21},
        "arguments":{"game":["--a"],"jvm":["-Xj"]},
        "libraries":[{"name":"g:a:1","downloads":{"artifact":{"url":"u1","sha1":"s","size":1}}},
                     {"name":"org.ow2.asm:asm-all:5","downloads":{"artifact":{"url":"u2"}}},
                     {"name":"n:only:1","natives":{"linux":"natives-linux-${arch}"}},
                     {"name":"mac:only:1","rules":[{"action":"allow","os":{"name":"osx"}}]}]}"#,
    );
    write(
        &d,
        "fabric",
        r#"{"id":"fabric","inheritsFrom":"1.0","mainClass":"Knot","arguments":{"game":["--b"]},
        "libraries":[{"name":"g:a:2","url":"https://maven.test"},{"name":"org.ow2.asm:asm:9","url":"https://maven.test/"}]}"#,
    );
    let v = load_resolved(&d, "fabric").unwrap();
    assert_eq!((v.main_class.as_str(), v.jar_id.as_str(), v.java_major()), ("Knot", "1.0", 21));
    let vars = HashMap::from([("natives_directory", "N".to_string()), ("classpath", "CP".to_string())]);
    assert_eq!(v.game_args(&env("linux"), &vars), ["--a", "--b"]);
    assert_eq!(v.jvm_args(&env("linux"), &vars), ["-Xj", "-Djava.library.path=N", "-cp", "CP"]);

    let libs = v.resolve_libraries(&env("linux"), &d, "https://libs/");
    let urls: Vec<&str> = libs.items.iter().map(|i| i.url.as_str()).collect();
    assert_eq!(
        urls,
        [
            "https://maven.test/g/a/2/a-2.jar",
            "https://maven.test/org/ow2/asm/asm/9/asm-9.jar",
            "https://libs/n/only/1/only-1-natives-linux-64.jar"
        ]
    );
    assert_eq!((libs.classpath.len(), libs.natives.len()), (2, 1));
}

#[test]
fn legacy_parent_is_replaced_by_child_game_arguments() {
    let d = crate::testutil::temp("babric");
    write(&d, "b1", r#"{"id":"b1","minecraftArguments":"${auth_player_name} ${auth_session}"}"#);
    write(&d, "babric", r#"{"id":"babric","inheritsFrom":"b1","arguments":{"game":["--user"]}}"#);
    write(&d, "jvmonly", r#"{"id":"jvmonly","inheritsFrom":"b1","arguments":{"jvm":["-Xz"]}}"#);
    let v = load_resolved(&d, "babric").unwrap();
    assert!(v.minecraft_arguments.is_empty());
    assert_eq!(v.game_args(&env("linux"), &HashMap::new()), ["--user"]);
    let v = load_resolved(&d, "jvmonly").unwrap();
    assert_eq!(v.game_args(&env("linux"), &HashMap::new()), ["${auth_player_name}", "${auth_session}"]);
}
