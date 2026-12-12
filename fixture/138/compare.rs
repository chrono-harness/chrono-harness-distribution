use std::env;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [binary, owner, rendered, scratch] = args.as_slice() else {
        panic!("expected binary, two original roots, and scratch directory")
    };
    let executable = fs::canonicalize(binary).unwrap();
    fs::create_dir(scratch).unwrap();
    let empty = scratch.join("empty");
    fs::create_dir(&empty).unwrap();
    let empty = fs::canonicalize(empty).unwrap();
    for (name, original, format, lines, source) in [
        (
            "owner",
            owner,
            "mise-overlay",
            (7, 8),
            ",\"channel_definition\":\"./.chrono-harness/install-policy.sh\"",
        ),
        ("rendered", rendered, "receipt", (11, 102), ""),
    ] {
        let candidate = scratch.join(name);
        let conf = candidate.join(".chrono-harness");
        fs::create_dir_all(&conf).unwrap();
        let plan = format!(
            r#"{{"tools":[{{"command":"fixture","repository":"example/project","selector":"pinned"}}],"selection":"{format}","bind_registered":true,"command_lines":{{"channel":{},"platform":{}}}{source},"resolver":{{"version":"unused","linux_sha256":"","macos_sha256":""}}}}"#,
            lines.0, lines.1
        );
        fs::write(conf.join("request.json"), plan).unwrap();
        symlink(&executable, conf.join("chrono-distribution")).unwrap();
        let entry = Path::new(".chrono-harness/install-tools.sh");
        fs::write(candidate.join(entry),"#!/bin/sh\nCHRONO_PUBLIC_SH_ENTRY=$0 exec .chrono-harness/chrono-distribution install-mise --host-root . --request .chrono-harness/request.json\n").unwrap();
        for channel in [
            "bad-selector",
            "stable",
            "v1.2.3",
            "preview",
            "bad_channel",
            "",
        ] {
            let run = |root: &Path| {
                Command::new("/bin/sh")
                    .arg(entry)
                    .current_dir(root)
                    .env("CHRONO_TOOL_CHANNEL", channel)
                    .env("PATH", &empty)
                    .output()
                    .unwrap()
            };
            let a = run(original);
            let b = run(&candidate);
            assert_eq!(a, b, "{name} {channel}");
            assert_eq!(b.status.code(), Some(1));
            assert!(!candidate.join(".chrono-harness/state").exists());
            println!("{name} {channel:?} identical");
        }
    }
}
