use std::{
    env, fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

const ENTRY: &str = ".chrono-harness/install-tools.sh";
const SELECTED: &str = ".chrono-harness/selected file.json";
fn run(root: &Path, path: &Path) -> std::process::Output {
    Command::new("/bin/sh")
        .arg(ENTRY)
        .current_dir(root)
        .env("PATH", path)
        .env_remove("CHRONO_TOOL_CHANNEL")
        .output()
        .unwrap()
}
fn main() {
    let args: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [binary, owner, rendered, dir] = &args[..] else {
        panic!("expected binary, owner checkout, rendered checkout and scratch")
    };
    fs::create_dir(dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let binary = binary.canonicalize().unwrap();
    for (label, original, selection, linux, macos, programs) in [
        ("owner", owner, "mise-overlay", 11, 18, 26),
        ("rendered", rendered, "receipt", 105, 112, 120),
    ] {
        let base = dir.join(label);
        let legacy = base.join("legacy");
        let new = base.join("candidate");
        let tools = base.join("bin");
        for root in [&legacy, &new] {
            fs::create_dir_all(root.join(".chrono-harness/state/tool-selection")).unwrap();
            fs::write(
                root.join(".chrono-harness/state/tool-selection/versions.toml"),
                b"previous",
            )
            .unwrap();
            symlink("..", root.join(".chrono-harness/linked")).unwrap();
        }
        fs::create_dir(&tools).unwrap();
        symlink("/usr/bin/uname", tools.join("uname")).unwrap();
        for name in ["install-tools.sh", "install-policy.sh", "install-target.sh"] {
            let relative = Path::new(".chrono-harness").join(name);
            if original.join(&relative).is_file() {
                fs::copy(original.join(&relative), legacy.join(relative)).unwrap();
            }
        }
        let plan = format!(
            r#"{{"tools":[{{"command":"fixture","repository":"example/project","selector":"pinned"}}],"selection":"{selection}","bind_registered":true,"command_lines":{{"platform":8}},"registry_commands":{{"selector_linux":{linux},"selector_macos":{macos},"programs":{programs}}},"resolver":{{"version":"unused","linux_sha256":"","macos_sha256":""}}}}"#
        );
        fs::write(new.join(".chrono-harness/request.json"), plan).unwrap();
        symlink(&binary, new.join(".chrono-harness/chrono-distribution")).unwrap();
        fs::write(new.join(ENTRY),"#!/bin/sh\nCHRONO_PUBLIC_SH_ENTRY=$0 exec .chrono-harness/chrono-distribution install-mise --host-root . --request .chrono-harness/request.json\n").unwrap();
        for (case, selected, data, status) in [
            ("jq absent", SELECTED, "{}", 127),
            ("invalid config path", "../outside", "{}", 1),
            ("symbolic link", ".chrono-harness/linked/absent", "{}", 1),
            ("missing selected file", "not-there", "{}", 1),
            ("empty tools", SELECTED, r#"{"tools":[]}"#, 4),
            (
                "unselected program",
                SELECTED,
                r#"{"tools":[{"program":"system-program"}]}"#,
                4,
            ),
            (
                "invalid program",
                SELECTED,
                r#"{"tools":[{"program":false}]}"#,
                5,
            ),
            ("syntax error", SELECTED, "{bad} ", 4),
            ("unsupported selector", "unused", "{}", 5),
            ("null platform", "unused", "{}", 5),
        ] {
            let config = match case {
                "unsupported selector" => r#"{"schema":"chrono-git-configs/v9"}"#.into(),
                "null platform" => r#"{"schema":"chrono-git-configs/v1","platforms":{}}"#.into(),
                _ => format!(
                    r#"{{"schema":"chrono-git-configs/v1","platforms":{{"linux-x86_64":"{selected}","macos-aarch64":"{selected}"}}}}"#
                ),
            };
            for root in [&legacy, &new] {
                fs::write(root.join(".chrono-harness/config.json"), &config).unwrap();
                fs::write(root.join(SELECTED), data).unwrap();
            }
            let a = run(&legacy, &tools);
            let b = run(&new, &tools);
            assert_eq!(a, b, "{label} {case}");
            if case == "syntax error" {
                assert!(!a.status.success(), "{label} {case}");
            } else {
                assert_eq!(a.status.code(), Some(status), "{label} {case}");
            }
            let status = a.status.code().unwrap();
            for root in [&legacy, &new] {
                assert_eq!(
                    fs::read(root.join(".chrono-harness/state/tool-selection/versions.toml"))
                        .unwrap(),
                    b"previous"
                );
                assert!(!root.join(".chrono-harness/bin").exists());
            }
            println!("{label} {case}: exit {status}, streams and receipt match");
            if case == "jq absent" {
                symlink("/usr/bin/jq", tools.join("jq")).unwrap();
            }
        }
    }
}
