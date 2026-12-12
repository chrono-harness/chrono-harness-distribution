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
fn paired_inputs(old: &mut String, request: &mut String, host: &str, policy: &str) {
    let selections: &[(&str, &str, &str, &str)] = match host {
        "distribution" => &[
            ("chrono-ci", "chrono-harness/chrono-harness-ci", "v0.1.26-alpha.3", "v0.1.27"),
            ("chrono-inputs", "chrono-harness/chrono-harness-inputs", "v0.1.17", "v0.1.18"),
            ("chrono-judge-cost", "chrono-harness/chrono-harness-judge-cost", "v0.1.8", "v0.1.9"),
            ("chrono-judge-mixed", "chrono-harness/chrono-harness-judge-mixed", "v0.1.11", "v0.1.12"),
            ("chrono-pr", "chrono-harness/chrono-harness-pr", "v0.1.30", "v0.1.31"),
            ("chrono-worktree", "chrono-harness/chrono-harness-worktree", "v0.1.27", "v0.1.28"),
        ],
        "test-git" => &[
            ("chrono-ci", "chrono-harness/chrono-harness-ci", "v0.1.24", "v0.1.27"),
        ],
        "judge-filemap" => &[
            ("chrono-ci", "chrono-harness/chrono-harness-ci", "v0.1.19", "v0.1.27"),
        ],
        "judge-routes" => &[
            ("chrono-ci", "chrono-harness/chrono-harness-ci", "v0.1.26-alpha.1", "v0.1.27"),
            ("chrono-judge-workflow", "chrono-harness/chrono-harness-judge-workflow", "v0.1.15", "v0.1.16"),
        ],
        _ => panic!("unexpected host {host}"),
    };
    for (command, repo, before, after) in selections {
        let row = format!("{command} {repo} {before}\n");
        let field = format!("\"command\": \"{command}\",\n      \"repository\": \"{repo}\",\n      \"selector\": \"{after}\"");
        assert_eq!(old.matches(&row).count(), 1);
        assert_eq!(request.matches(&field).count(), 1);
        match policy {
            "historical" => *request = request.replace(&field, &field.replace(after, before)),
            "current" => *old = old.replace(&row, &row.replace(before, after)),
            _ => panic!("unexpected policy {policy}"),
        }
    }
}
fn main() {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [mock, source, candidate, dir, mode, name, policy] = &args[..] else {
        panic!("expected mock, baseline, candidate, scratch and public invocation")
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
        let mut old = fs::read_to_string(source.join(ENTRY)).unwrap();
        let policy = policy.to_str().unwrap();
        let mut request = fs::read_to_string(candidate.join(HARNESS).join("installer/request.json")).unwrap();
        paired_inputs(&mut old, &mut request, name.to_str().unwrap(), policy);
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
        let (package, entry) = match mode.to_str().unwrap() {
            "root" => (host.clone(), PathBuf::from(ENTRY)),
            "absolute" | "relative" | "symlink" => {
                let package = dir.join("separate package");
                fs::create_dir_all(package.join(HARNESS)).unwrap();
                let entry = match mode.to_str().unwrap() {
                    "absolute" => package.join(ENTRY),
                    "relative" => Path::new("../separate package").join(ENTRY),
                    "symlink" => {
                        let alias = host.join("linked command.sh");
                        symlink(package.join(ENTRY), &alias).unwrap();
                        alias
                    }
                    _ => unreachable!(),
                };
                // A caller is allowed to have its own independent installation request.
                let decoy = harness.join("installer");
                fs::create_dir(&decoy).unwrap();
                fs::write(decoy.join("request.json"), "caller-owned data").unwrap();
                (package, entry)
            }
            _ => panic!("unknown invocation"),
        };
        let installer = package.join(HARNESS).join("installer");
        fs::create_dir(&installer).unwrap();
        let published = candidate.join(HARNESS).join("installer");
        fs::write(installer.join("request.json"), request).unwrap();
        let asset = if cfg!(target_os = "macos") {
            "chrono-distribution-macos-aarch64"
        } else {
            "chrono-distribution-linux-x86_64"
        };
        fs::copy(published.join(asset), installer.join(asset)).unwrap();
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
            let replay = |script: &str| {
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
                fs::write(package.join(ENTRY), script).unwrap();
                fs::write(host.join("trace"), "").unwrap();
                let mut cmd = Command::new("/bin/sh");
                cmd.arg(&entry)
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
            if package != host {
                assert_eq!(
                    fs::read(harness.join("installer/request.json")).unwrap(),
                    b"caller-owned data"
                );
                assert_eq!(fs::read_dir(&package).unwrap().count(), 1);
                assert_eq!(fs::read_dir(package.join(HARNESS)).unwrap().count(), 2);
                assert_eq!(fs::read_dir(&installer).unwrap().count(), 2);
            }
            if let Some(missing) = fail.strip_prefix('-') {
                symlink(&mock, helpers.join(missing)).unwrap();
            }
            if a != b {
                eprintln!("{kind} {case} discrepancy; old {:?} {}; new {:?} {}; command trace equal {}; files equal {}", a.0.status.code(),String::from_utf8_lossy(&a.0.stderr).trim_end(),b.0.status.code(),String::from_utf8_lossy(&b.0.stderr).trim_end(),a.1==b.1,a.2==b.2);
                failures += 1;
            }
            println!(
                "{policy} {mode:?} {kind} {case}: status {:?}, {} calls, {} file entries",
                a.0.status.code(),
                a.1.lines().count(),
                a.2.len()
            );
            count += 1;
        }
        assert_eq!(count, 22);
    }
    assert_eq!(failures, 0, "differential cases");
}
