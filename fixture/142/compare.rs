use std::{
    collections::BTreeMap,
    env, fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

const ENTRY: &str = ".chrono-harness/install-tools.sh";
const CONF: &str = ".config/mise/conf.d";
fn run(host: &Path, path: &Path, fixed: bool) -> std::process::Output {
    let mut cmd = Command::new("/bin/sh");
    cmd.arg(ENTRY)
        .current_dir(host)
        .env("PATH", path)
        .env_remove("CHRONO_TOOL_CHANNEL")
        .env_remove("CHRONO_CI_FIXED_PINS");
    if fixed {
        cmd.env("CHRONO_CI_FIXED_PINS", "pins with spaces.toml");
    }
    cmd.output().unwrap()
}
fn files(host: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut contents = BTreeMap::new();
    for entry in fs::read_dir(host.join(CONF)).unwrap() {
        let dir = entry.unwrap().path();
        assert!(dir
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with(".chrono-install."));
        contents.insert(String::from("directory"), vec![]);
        for entry in fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            contents.insert(
                entry.file_name().into_string().unwrap(),
                fs::read(entry.path()).unwrap(),
            );
        }
        fs::remove_dir_all(&dir).unwrap();
    }
    contents
}
fn main() {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [binary, owner, rendered, dir] = &args[..] else {
        panic!("expected binary, two original checkouts and scratch");
    };
    let exe = binary.canonicalize().unwrap();
    fs::create_dir(dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    for (name, source, selection, work, settings, cleanup, lines) in [
        ("owner", owner, "mise-overlay", 33, 43, 36, (11, 18, 26)),
        (
            "rendered",
            rendered,
            "receipt",
            127,
            139,
            130,
            (105, 112, 120),
        ),
    ] {
        let host = dir.join(name);
        let harness = host.join(".chrono-harness");
        let config = host.join(CONF);
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&harness).unwrap();
        let old = fs::read(source.join(ENTRY)).unwrap();
        for item in ["install-policy.sh", "install-target.sh"] {
            let from = source.join(".chrono-harness").join(item);
            if from.exists() {
                fs::copy(from, harness.join(item)).unwrap();
            }
        }
        fs::write(
            harness.join("config.json"),
            br#"{"tools":[{"program":".chrono-harness/bin/fixture"}]}"#,
        )
        .unwrap();
        fs::write(host.join("pins with spaces.toml"), b"# fixed\n").unwrap();
        symlink(&exe, harness.join("chrono-distribution")).unwrap();
        let (linux, macos, programs) = lines;
        let plan = format!(
            r#"{{"tools":[{{"command":"fixture","repository":"example/project","selector":"pinned"}}],"selection":"{selection}","bind_registered":true,"command_lines":{{"platform":8,"work":{work},"cleanup_work":{cleanup},"fixed_pins":138}},"mise_settings_line":{settings},"registry_commands":{{"selector_linux":{linux},"selector_macos":{macos},"programs":{programs}}},"resolver":{{"version":"unused","linux_sha256":"","macos_sha256":""}}}}"#
        );
        fs::write(harness.join("request.json"), plan).unwrap();
        let new=b"#!/bin/sh\nCHRONO_PUBLIC_SH_ENTRY=$0 exec .chrono-harness/chrono-distribution install-mise --host-root . --request .chrono-harness/request.json\n";
        for (case, add, fixed) in [
            ("mktemp absent", vec![], false),
            ("mise and rm absent", vec!["mktemp"], false),
            ("mise absent", vec!["mktemp", "rm"], false),
            ("fixed cat absent", vec!["mktemp", "rm"], true),
            (
                "fixed cat then missing mise",
                vec!["mktemp", "rm", "cat"],
                true,
            ),
            (
                "fixed cat then missing mise and rm",
                vec!["mktemp", "cat"],
                true,
            ),
        ] {
            let tools = host.join(case);
            fs::create_dir(&tools).unwrap();
            for command in ["uname", "jq"].into_iter().chain(add) {
                let path = [Path::new("/usr/bin"), Path::new("/bin")]
                    .into_iter()
                    .map(|p| p.join(command))
                    .find(|p| p.is_file())
                    .unwrap();
                symlink(path, tools.join(command)).unwrap();
            }
            let run_entry = |src: &[u8]| {
                fs::write(host.join(ENTRY), src).unwrap();
                let output = run(&host, &tools, fixed);
                let state = files(&host);
                assert!(!harness.join("bin").exists());
                (output, state)
            };
            let before = run_entry(&old);
            let after = run_entry(new);
            assert_eq!(before, after, "{name} {case}");
            assert!(!before.0.status.success(), "{name} {case}");
            println!(
                "{name} {case}: status {:?}, streams and {} scratch entries matched",
                before.0.status.code(),
                before.1.len()
            );
        }
    }
}
