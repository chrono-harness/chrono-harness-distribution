use std::{
    collections::BTreeMap,
    env, fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const ENTRY: &str = ".chrono-harness/install-tools.sh";
const HARNESS: &str = ".chrono-harness";
const CONF: &str = ".config/mise/conf.d";
fn line(script: &str, text: &str) -> usize {
    script
        .lines()
        .position(|s| s.contains(text))
        .unwrap_or_else(|| panic!("missing: {text}"))
        + 1
}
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
    let [binary, mock, dev, main, dir, adopters] = &args[..] else {
        panic!(
            "expected released installer, mock, original dev/main trees, scratch and adopter files"
        )
    };
    let adopters = adopters.canonicalize().unwrap();
    let binary = binary.canonicalize().unwrap();
    let mock = mock.canonicalize().unwrap();
    fs::create_dir(dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let parent = dir.join("temp");
    fs::create_dir(&parent).unwrap();
    let mut failures = 0;
    for (kind, source) in [("dev", dev), ("main", main)] {
        let registered = false;
        let format = "receipt";
        let host = dir.join(kind);
        let helpers = host.join("path");
        fs::create_dir_all(&helpers).unwrap();
        for name in [
            "sed",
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
        let mut policy = None;
        for f in ["install-policy.sh", "install-target.sh"] {
            let from = source.join(HARNESS).join(f);
            if from.is_file() {
                fs::copy(&from, harness.join(f)).unwrap();
                if f == "install-policy.sh" {
                    policy = Some(fs::read_to_string(from).unwrap());
                }
            }
        }
        let old = fs::read_to_string(source.join(ENTRY)).unwrap();
        let policy_script = policy.as_deref().unwrap_or(&old);
        let table = old
            .split_once("done <<'TOOLS'\n")
            .unwrap()
            .1
            .split_once("\nTOOLS\n")
            .unwrap()
            .0;
        let mut tools = Vec::new();
        let mut disabled = Vec::new();
        for row in table.lines() {
            let cols: Vec<_> = row.split_whitespace().collect();
            assert_eq!(cols.len(), 3);
            tools.push(format!(
                r#"{{"command":"{}","repository":"{}","selector":"{}"}}"#,
                cols[0], cols[1], cols[2]
            ));
            if cols[0] != "chrono-cache" {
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
        let seed_version = old
            .split_once("chrono-harness-host-release/releases/download/v")
            .unwrap()
            .1
            .split('/')
            .next()
            .unwrap();
        let mut sites = BTreeMap::new();
        for (key, text) in [
            ("work", "work=$(mktemp"),
            ("cleanup_work", "rm -rf -- \"$work\""),
            ("cleanup_downloads", "rm -rf -- \"$downloads\""),
            ("platform", "select_platform \"$("),
            ("channel", "grep -Eq"),
            ("downloads", "downloads=$(mktemp"),
            ("download_seed", "curl --disable"),
            ("executable", "chmod 700"),
            ("pages", "mkdir \"$pages\""),
            ("fetch_page", "if curl "),
            ("page_state", "state=$("),
            (
                "resolve",
                if kind == "dev" {
                    "--fresh-mise-tool"
                } else {
                    "--mise-tool"
                },
            ),
            ("version", "version=$(mise config"),
            ("checksum", "expected=$(mise config"),
            ("digest_sha256sum", "digest=$(sha256sum"),
            ("digest_shasum", "digest=$(shasum"),
            ("install_selected", "then mise -C"),
            ("install_remaining", "mise -C \"$work\" install\n"),
            ("installed_which", "executable=$(mise -C"),
        ] {
            let n = if key == "install_remaining" {
                old.lines()
                    .position(|s| s == "mise -C \"$work\" install")
                    .unwrap()
                    + 1
            } else {
                line(&old, text)
            };
            sites.insert(key, n);
        }
        if kind == "main" {
            sites.insert("refresh_recipe", line(&old, "sed \"s|"));
        }
        for (key, text) in [
            ("publish", "mv -f \"$1\""),
            ("remove_empty", "rm -f \"$3\""),
            ("binding_which", "selected=$(mise which"),
            ("verified_path", "selected=$(cat"),
        ] {
            sites.insert(key, line(policy_script, text));
        }
        if registered {
            sites.insert("bin", line(&old, "mkdir -p \"$bin\""));
            sites.insert("link", line(&old, "ln -sfn"));
        }
        if format == "mise-overlay" {
            sites.insert("record_mise", line(&old, "record_verified_executable mise"));
        } else {
            for (key, text) in [
                ("other_checksum", "other=$(mise config"),
                ("selection", "mkdir -p \"$selection\""),
                ("remove_legacy", "rm -f \"$legacy\""),
            ] {
                sites.insert(key, line(&old, text));
            }
        }
        let lines = sites
            .iter()
            .map(|(k, v)| format!(r#""{k}":{v}"#))
            .collect::<Vec<_>>()
            .join(",");
        let registry = if registered {
            format!(
                r#","registry_commands":{{"selector_linux":{},"selector_macos":{},"programs":{}}}"#,
                line(&old, "config=$(jq"),
                line(&old, "end' \"$registry\""),
                line(&old, "programs=$(jq")
            )
        } else {
            String::new()
        };
        let definition = if kind == "owner" {
            r#","channel_definition":"./.chrono-harness/install-policy.sh""#
        } else {
            ""
        };
        let output = if kind == "main" {
            r#""output":"mise-tool-with-sed","#
        } else {
            ""
        };
        let plan = format!(
            r#"{{"tools":[{}],"selection":"{format}","bind_registered":{registered},"ignore_ci_fixed_pins":true,"command_lines":{{{lines}}},"mise_settings_line":{}{registry}{definition},"resolver":{{{output}"version":"{seed_version}","linux_sha256":"{}","macos_sha256":"{}"}}}}"#,
            tools.join(","),
            line(&old, "disabled=$(mise settings"),
            hashes[1],
            hashes[0]
        );
        fs::write(harness.join("request.json"), &plan).unwrap();
        fs::write(dir.join(format!("{kind}-request.json")), &plan).unwrap();
        let dest = harness.join("installer");
        let os = if cfg!(target_os = "macos") {
            "darwin"
        } else {
            "linux"
        };
        fs::create_dir_all(dest.join(os)).unwrap();
        let expected_request = adopters.join(kind).join("request.json");

        fs::copy(expected_request, dest.join("request.json")).unwrap();
        symlink(&binary, dest.join(os).join("chrono-distribution")).unwrap();
        let launch = fs::read_to_string(adopters.join(kind).join("install-tools.sh")).unwrap();
        fs::create_dir(host.join("installed")).unwrap();
        for row in table.lines() {
            let command = row.split_whitespace().next().unwrap();
            fs::write(
                host.join("installed").join(command),
                format!("fixture binary {command}"),
            )
            .unwrap();
        }
        fs::write(host.join("pins"), "[tools.\"http:chrono-cache\"]\n").unwrap();
        let digest = "1".repeat(64);
        let mut count = 0;
        for (case, fail, channel, fixed, bad_binding) in [
            ("default", "", "", false, false),
            ("stable", "", "stable", false, false),
            ("preview", "", "preview", false, false),
            ("exact", "", "v2.3.4", false, false),
            ("invalid", "", "all", false, false),
            ("unsafe", "", "a/b", false, false),
            ("empty path", "empty-path", "stable", false, false),
            ("all disabled", "disabled", "", false, false),
            ("all 21 enabled", "all-enabled", "", false, false),
            ("previous receipt", "", "", false, true),
            ("fixed CI ignored", "", "", true, false),
            ("config first failure", "config", "", false, true),
            ("install first failure", "install", "", false, true),
            ("digest first failure", "sha256sum", "", false, true),
            ("curl first failure", "curl", "stable", false, true),
            ("sed first failure", "sed", "stable", false, true),
            ("resolver first failure", "resolver", "stable", false, true),
            ("missing sed", "-sed", "preview", false, true),
            ("missing mktemp", "-mktemp", "", false, true),
            ("missing curl", "-curl", "preview", false, true),
            ("missing chmod", "-chmod", "preview", false, true),
            ("missing mkdir", "-mkdir", "preview", false, true),
            ("missing mv", "-mv", "preview", false, true),
            ("missing mise", "-mise", "", false, true),
            ("missing rm", "-rm", "", false, true),
        ] {
            if let Some(missing) = fail.strip_prefix('-') {
                fs::remove_file(helpers.join(missing)).unwrap();
            }
            let replay = |entry: &str| -> (Output, String, BTreeMap<PathBuf, Vec<u8>>) {
                clear_dir(&parent);
                fs::create_dir_all(&parent).unwrap();
                for path in [config.clone(), harness.join("state"), harness.join("bin")] {
                    clear_dir(&path);
                }
                fs::create_dir_all(&config).unwrap();
                fs::write(config.join("chrono-harness.toml"), "fixture pinned recipe").unwrap();
                fs::write(harness.join("config.json"),r#"{"tools":[{"program":".chrono-harness/bin/chrono-cache"},{"program":".chrono-harness/bin/mise"}]}"#).unwrap();
                if bad_binding {
                    let receipt = harness.join("state/tool-selection");
                    fs::create_dir_all(&receipt).unwrap();
                    fs::write(receipt.join("versions.toml"), b"unchanged until publish").unwrap();
                }
                let all_disabled = table
                    .lines()
                    .map(|s| format!(r#""http:{}""#, s.split_whitespace().next().unwrap()))
                    .collect::<Vec<_>>()
                    .join(",");
                fs::write(
                    host.join("disabled"),
                    format!(
                        "[{}]",
                        if fail == "disabled" {
                            all_disabled
                        } else if fail == "all-enabled" {
                            String::new()
                        } else {
                            disabled.join(",")
                        }
                    ),
                )
                .unwrap();
                fs::write(host.join(ENTRY), entry).unwrap();
                fs::write(host.join("trace"), "").unwrap();
                let mut cmd = Command::new("/bin/sh");
                cmd.arg(ENTRY)
                    .current_dir(&host)
                    .env(
                        "PATH",
                        if fail == "empty-path" {
                            host.join("empty-path")
                        } else {
                            helpers.clone()
                        },
                    )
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
                    cmd.env("CHRONO_CI_FIXED_PINS", host.join("pins"));
                }
                let output = cmd.output().unwrap();
                (output, fs::read_to_string(host.join("trace")).unwrap(), {
                    let mut result = host_files(&host);
                    state(&parent, &dir, &mut result);
                    result
                })
            };
            let a = replay(&old);
            let b = replay(&launch);
            if let Some(missing) = fail.strip_prefix('-') {
                symlink(&mock, helpers.join(missing)).unwrap();
            }
            if fail == "all-enabled" {
                assert!(a.0.status.success(), "original {kind} full installation");
                for row in table.lines() {
                    let command = row.split_whitespace().next().unwrap();
                    assert!(a.1.contains(command), "missing {command} in {kind}");
                }
            }
            if a != b {
                for key in a.2.keys().chain(b.2.keys()) {
                    if a.2.get(key) != b.2.get(key) {
                        eprintln!(
                            "file {key:?}: original {:?}, new {:?}",
                            a.2.get(key).map(Vec::len),
                            b.2.get(key).map(Vec::len)
                        );
                    }
                }
                eprintln!("{kind} {case} discrepancy; old {:?} {}; new {:?} {}; command trace equal {}; files equal {}", a.0.status.code(),String::from_utf8_lossy(&a.0.stderr).trim_end(),b.0.status.code(),String::from_utf8_lossy(&b.0.stderr).trim_end(),a.1==b.1,a.2==b.2);
                eprintln!("old trace {}\nnew trace {}", a.1, b.1);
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
        assert_eq!(count, 25);
    }
    assert_eq!(failures, 0, "differential cases");
}
