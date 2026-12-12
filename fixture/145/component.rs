use std::{
    collections::BTreeMap,
    env, fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

const ENTRY: &str = ".chrono-harness/install-tools.sh";
const HARNESS: &str = ".chrono-harness";
const CONF: &str = ".config/mise/conf.d";
fn state(dir: &Path, base: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
    if !dir.exists() {
        return;
    }
    for entry in fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        let ty = p.symlink_metadata().unwrap().file_type();
        let value = if ty.is_dir() {
            state(&p, base, out);
            b"directory".to_vec()
        } else if ty.is_symlink() {
            fs::read_link(&p)
                .unwrap()
                .as_os_str()
                .as_encoded_bytes()
                .to_vec()
        } else {
            fs::read(&p).unwrap()
        };
        out.insert(p.strip_prefix(base).unwrap().to_owned(), value);
    }
}
fn host_files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut entries = BTreeMap::new();
    for p in [CONF, ".chrono-harness/bin", ".chrono-harness/state"] {
        state(&root.join(p), root, &mut entries);
    }
    entries
}
fn clear_dir(p: &Path) {
    if p.is_dir() {
        fs::remove_dir_all(p).unwrap();
    }
}
fn main() {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [mock, source, candidate, dir] = &args[..] else {
        panic!("expected mock, baseline, candidate and scratch")
    };
    let mock = mock.canonicalize().unwrap();
    fs::create_dir(dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let parent = dir.join("temp");
    fs::create_dir(&parent).unwrap();
    let mut failures = 0;
    {
        let kind = "host";
        let registered = false;
        let host = dir.join(kind);
        let helpers = host.join("path");
        fs::create_dir_all(&helpers).unwrap();
        for name in [
            "uname",
            "jq",
            "mktemp",
            "mise",
            "rm",
            "mkdir",
            "mv",
            "ln",
            "cat",
            "realpath",
            "grep",
            "sha256sum",
            "shasum",
            "curl",
            "chmod",
        ] {
            symlink(&mock, helpers.join(name)).unwrap();
        }
        let harness = host.join(HARNESS);
        fs::create_dir(&harness).unwrap();
        for f in ["install-policy.sh", "install-target.sh"] {
            let from = source.join(HARNESS).join(f);
            if from.is_file() {
                fs::copy(&from, harness.join(f)).unwrap();
            }
        }
        let old = fs::read_to_string(source.join(ENTRY)).unwrap();
        let table = old
            .split_once("done <<'TOOLS'\n")
            .unwrap()
            .1
            .split_once("\nTOOLS\n")
            .unwrap()
            .0;
        let mut disabled = Vec::new();
        for row in table.lines() {
            let cols: Vec<_> = row.split_whitespace().collect();
            assert_eq!(cols.len(), 3);
            if !["chrono-cache", "chrono-ci", "chrono-pr", "chrono-inputs"].contains(&cols[0]) {
                disabled.push(format!(r#""http:{}""#, cols[0]));
            }
        }
        fs::write(host.join("disabled"), format!("[{}]", disabled.join(","))).unwrap();
        let config = host.join(CONF);
        fs::create_dir_all(&config).unwrap();
        let seed_line = old
            .lines()
            .find(|s| s.starts_with("select_platform "))
            .unwrap();
        let hashes: Vec<_> = seed_line.split_whitespace().rev().take(2).collect();
        let seed_hash = if cfg!(target_os = "macos") {
            hashes[0]
        } else {
            hashes[1]
        };
        let launch = fs::read_to_string(candidate.join(ENTRY)).unwrap();
        let installer = harness.join("installer");
        fs::create_dir(&installer).unwrap();
        let published = candidate.join(HARNESS).join("installer");
        fs::copy(
            published.join("request.json"),
            installer.join("request.json"),
        )
        .unwrap();
        let asset = if cfg!(target_os = "macos") {
            "chrono-distribution-macos-aarch64"
        } else {
            "chrono-distribution-linux-x86_64"
        };
        fs::copy(published.join(asset), installer.join(asset)).unwrap();
        let issuer = dir.join("script owner");
        let issuer_install = issuer.join(HARNESS).join("installer");
        fs::create_dir_all(&issuer_install).unwrap();
        fs::copy(published.join(asset), issuer_install.join(asset)).unwrap();
        fs::copy(
            published.join("request.json"),
            issuer_install.join("request.json"),
        )
        .unwrap();
        fs::create_dir(host.join("installed")).unwrap();
        fs::write(host.join("installed/chrono-cache"), b"fixture binary cache").unwrap();
        fs::write(host.join("installed/chrono-ci"), b"fixture binary ci").unwrap();
        fs::write(host.join("installed/chrono-pr"), b"fixture binary pr").unwrap();
        fs::write(
            host.join("installed/chrono-inputs"),
            b"fixture binary inputs",
        )
        .unwrap();
        fs::write(host.join("pins"), "[tools.\"http:chrono-cache\"]\n").unwrap();
        let digest = "1".repeat(64);
        let mut count = 0;
        for (case, fail, channel, fixed, bad_binding) in [
            ("pinned success", "", "", false, false),
            ("foreign absolute pinned", "", "", false, false),
            ("foreign relative pinned", "", "", false, false),
            ("foreign absolute invalid", "", "invalid!", false, false),
            ("foreign absolute dynamic", "", "stable", false, false),
            ("foreign absolute first error", "install", "", false, false),
            ("foreign absolute fixed", "", "", true, false),
            ("recipe rejected", "config", "", false, false),
            ("install rejected", "install", "", false, false),
            ("digest refused", "sha256sum", "", false, false),
            ("publish refused", "rm", "", false, false),
            ("existing destination", "", "", false, true),
            ("dynamic success", "", "stable", false, false),
            ("download rejected", "curl", "preview", false, false),
            ("fixed receipt", "", "", true, false),
            ("missing fixed file", "missing-fixed-input", "", true, false),
            ("link refused", "ln", "", false, false),
            ("missing cat on binding", "-cat", "", false, false),
            ("missing fixed cat", "-cat", "", true, false),
            ("missing fixed grep", "-grep", "", true, false),
            ("missing realpath", "-realpath", "", false, false),
            ("missing ln", "-ln", "", false, false),
            ("missing mktemp", "-mktemp", "", false, false),
            ("missing mkdir", "-mkdir", "", false, false),
            ("missing rm", "-rm", "", false, false),
            ("missing mv", "-mv", "stable", false, false),
            ("missing curl", "-curl", "stable", false, false),
            ("missing chmod", "-chmod", "stable", false, false),
        ] {
            if let Some(missing) = fail.strip_prefix('-') {
                fs::remove_file(helpers.join(missing)).unwrap();
            }
            let replay = |entry: &str| {
                clear_dir(&parent);
                fs::create_dir(&parent).unwrap();
                for path in [config.clone(), harness.join("state"), harness.join("bin")] {
                    clear_dir(&path);
                }
                fs::create_dir_all(&config).unwrap();
                fs::write(config.join("chrono-harness.toml"), "fixture pinned recipe").unwrap();
                fs::write(harness.join("config.json"),r#"{"tools":[{"program":".chrono-harness/bin/chrono-cache"},{"program":".chrono-harness/bin/mise"}]}"#).unwrap();
                if bad_binding && registered {
                    fs::create_dir_all(harness.join("bin")).unwrap();
                    fs::write(harness.join("bin/mise"), b"existing").unwrap();
                }
                let foreign = case.starts_with("foreign ");
                let script = if foreign {
                    issuer.join(ENTRY)
                } else {
                    host.join(ENTRY)
                };
                if foreign {
                    fs::write(installer.join("request.json"), b"wrong caller request").unwrap();
                } else {
                    fs::copy(
                        published.join("request.json"),
                        installer.join("request.json"),
                    )
                    .unwrap();
                }
                fs::write(&script, entry).unwrap();
                fs::write(host.join("trace"), "").unwrap();
                let mut cmd = Command::new("/bin/sh");
                let argument = if case.starts_with("foreign relative") {
                    PathBuf::from("..").join("script owner").join(ENTRY)
                } else if foreign {
                    script
                } else {
                    PathBuf::from(ENTRY)
                };
                cmd.arg(argument)
                    .current_dir(&host)
                    .env("PATH", &helpers)
                    .env("TMPDIR", &parent)
                    .env_remove("GITHUB_TOKEN")
                    .env_remove("CHRONO_TOOL_CHANNEL")
                    .env_remove("CHRONO_CI_FIXED_PINS")
                    .env("REPLAY_FAIL", fail)
                    .env("REPLAY_DIGEST", &digest)
                    .env("REPLAY_SEED_DIGEST", seed_hash);
                if !channel.is_empty() {
                    cmd.env("CHRONO_TOOL_CHANNEL", channel);
                }
                if fixed {
                    let name = if fail == "missing-fixed-input" {
                        "missing"
                    } else {
                        "pins"
                    };
                    cmd.env("CHRONO_CI_FIXED_PINS", host.join(name));
                }
                let output = cmd.output().unwrap();
                let mut temp_files = BTreeMap::new();
                state(&parent, &parent, &mut temp_files);
                (
                    output,
                    fs::read_to_string(host.join("trace")).unwrap(),
                    host_files(&host),
                    temp_files,
                )
            };
            let a = replay(&old);
            let b = replay(&launch);
            if let Some(missing) = fail.strip_prefix('-') {
                symlink(&mock, helpers.join(missing)).unwrap();
            }
            if a != b {
                eprintln!("{kind} {case} discrepancy; old {:?} {}; new {:?} {}; command trace equal {}; files equal {}", a.0.status.code(),String::from_utf8_lossy(&a.0.stderr).trim_end(),b.0.status.code(),String::from_utf8_lossy(&b.0.stderr).trim_end(),a.1==b.1,a.2==b.2);
                failures += 1;
            }
            println!(
                "{kind} {case}: status {:?}, {} calls, {} file entries",
                a.0.status.code(),
                a.1.lines().count(),
                a.2.len()
            );
            count += 1;
        }
        assert_eq!(count, 28);
    }
    let empty = dir.join("empty caller");
    fs::create_dir(&empty).unwrap();
    for case in [source, candidate] {
        let script = case.canonicalize().unwrap().join(ENTRY);
        let result = Command::new("/bin/sh")
            .arg(script)
            .current_dir(&empty)
            .env("CHRONO_TOOL_CHANNEL", "invalid!")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
        assert_eq!(result.stderr, b"Invalid CHRONO_TOOL_CHANNEL.\n");
        assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
    }
    println!("host absolute path from empty caller: matched invalid channel, no writes");
    assert_eq!(failures, 0, "differential cases");
}
