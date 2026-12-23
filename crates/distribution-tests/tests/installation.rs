#![allow(unexpected_cfgs)]
#[cfg(not(verus_keep_ghost))]
use verus_builtin_macros::verus;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

verus! {
/// Expected bytes of fixtures/installer-ok.sh, independently of the packer and hash library.
fn installer_fixture_identity(digest: &String, size: u64) -> (accepted: bool)
    ensures accepted == (size == 17 && digest@ == "306c6ca7407560340797866e077e053627ad409277d1b9da58106fce4cf717cb"@),
{
    size == 17 && digest.eq(&"306c6ca7407560340797866e077e053627ad409277d1b9da58106fce4cf717cb".to_string())
}
}

#[cfg(test)]
use chrono_distribution::{Asset, Release, Source, adopt, install, platform, run};
#[cfg(test)]
use serde_json::{Value, json};
#[cfg(test)]
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};
#[cfg(test)]
use tempfile::{TempDir, tempdir};

#[cfg(test)]
fn file_identity(path: &Path) -> std::io::Result<(String, u64)> {
    let bytes = fs::read(path)?;
    Ok((hex::encode(Sha256::digest(&bytes)), bytes.len() as u64))
}

// The interpreter mock accepts only the fixed generated-template domain.
// Its native effects retain the original command/stream/status assertions;
// this does not establish real Shell execution correctness.
#[cfg(test)]
fn bootstrap_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_distribution-transport-fixture"));
    command
        .arg("bootstrap")
        .env(
            "CHRONO_FIXTURE_INSTALLER",
            env!("CARGO_BIN_EXE_chrono-distribution-test-cli"),
        )
        .env(
            "CHRONO_FIXTURE_CURL",
            env!("CARGO_BIN_EXE_distribution-transport-fixture"),
        );
    command
}
#[cfg(test)]
fn shell_tools(root: &Path) -> PathBuf {
    let tools = root.join("system-tools");
    fs::create_dir(&tools).unwrap();
    tools
}
#[cfg(test)]
fn shell_environment(command: &mut Command, tools: &Path, downloads: &Path) {
    command.env("PATH", tools).env("TMPDIR", downloads);
}
#[cfg(test)]
fn asset_command(path: PathBuf) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_distribution-transport-fixture"));
    command.arg("asset").arg(path);
    command
}

#[cfg(test)]
fn save(path: &Path, v: &Value) {
    fs::write(path, serde_json::to_vec_pretty(v).unwrap()).unwrap();
}
#[cfg(test)]
struct Fixture {
    host: TempDir,
    release: TempDir,
    manifest: PathBuf,
}
#[cfg(test)]
impl Fixture {
    fn new() -> Self {
        Self::for_platform(&platform())
    }
    fn for_platform(key: &str) -> Self {
        let host = tempdir().unwrap();
        let release = tempfile::Builder::new()
            .prefix("chrono release's $literal `literal` ")
            .tempdir()
            .unwrap();
        let mut tools = BTreeMap::new();
        for (name, body) in [
            (
                "chrono-distribution",
                include_bytes!("fixtures/installer-ok.sh").as_slice(),
            ),
            ("alpha", include_bytes!("fixtures/alpha-v1.sh")),
            ("beta", include_bytes!("fixtures/beta-v1.sh")),
        ] {
            let file = format!("{name}-{key}");
            let path = release.path().join(&file);
            fs::write(&path, body).unwrap();
            let (sha256, size) = file_identity(&path).unwrap();
            tools.insert(name.into(), Asset { file, sha256, size });
        }
        let r = Release {
            schema: "chrono-release/v1".into(),
            version: "v0.1.0-beta.1".into(),
            source_commit: "1".repeat(40),
            source_tree: "2".repeat(40),
            platforms: BTreeMap::from([(key.to_owned(), tools)]),
        };
        let manifest = release.path().join("release.json");
        save(&manifest, &serde_json::to_value(r).unwrap());
        Self {
            host,
            release,
            manifest,
        }
    }
    fn adopt(&self) {
        adopt(
            self.host.path(),
            &self.manifest,
            Source::Directory {
                path: self.release.path().into(),
            },
            &["alpha".into(), "beta".into()],
            false,
        )
        .unwrap();
    }
    fn edit_lock(&self, edit: impl FnOnce(&mut Value)) {
        let p = self.host.path().join(".chrono-harness/distribution.json");
        let mut v: Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
        edit(&mut v);
        save(&p, &v);
    }
    fn binary(&self, n: &str) -> PathBuf {
        self.host.path().join(format!(".chrono-harness/bin/{n}"))
    }
    fn changed_release(&self) {
        let mut r: Value = serde_json::from_slice(&fs::read(&self.manifest).unwrap()).unwrap();
        r["version"] = json!("v0.1.0-beta.2");
        for (n, body) in [
            ("alpha", include_bytes!("fixtures/alpha-v2.sh").as_slice()),
            ("beta", include_bytes!("fixtures/beta-v2.sh")),
        ] {
            let path = self.release.path().join(format!("{n}-{}", platform()));
            fs::write(&path, body).unwrap();
            let (hash, size) = file_identity(&path).unwrap();
            r["platforms"][platform()][n]["sha256"] = json!(hash);
            r["platforms"][platform()][n]["size"] = json!(size);
        }
        save(&self.manifest, &r);
        adopt(
            self.host.path(),
            &self.manifest,
            Source::Directory {
                path: self.release.path().into(),
            },
            &["alpha".into(), "beta".into()],
            true,
        )
        .unwrap();
    }
}

#[test]
fn adoption_selects_exact_destinations_and_preserves_the_prior_lock_on_first_error() {
    let fixture = Fixture::new();
    let select = |members: &[&str], replace| {
        adopt(
            fixture.host.path(),
            &fixture.manifest,
            Source::Directory {
                path: fixture.release.path().into(),
            },
            &members
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>(),
            replace,
        )
    };
    select(&["beta"], false).unwrap();
    let lock = fixture
        .host
        .path()
        .join(".chrono-harness/distribution.json");
    let launcher = fixture.host.path().join(".chrono-harness/install.sh");
    let original = fs::read(&lock).unwrap();
    let original_launcher = fs::read(&launcher).unwrap();
    let parsed: Value = serde_json::from_slice(&original).unwrap();
    assert_eq!(
        parsed["install"],
        json!({"beta": ".chrono-harness/bin/beta"})
    );
    for invalid in [
        Source::Directory { path: ".".into() },
        Source::Directory {
            path: fixture.manifest.clone(),
        },
        Source::Https {
            base_url: "http://release.example.invalid".into(),
            curl: "fixture".into(),
        },
        Source::Https {
            base_url: "https://release.example.invalid/?v=1".into(),
            curl: "fixture".into(),
        },
        Source::Https {
            base_url: "https://release.example.invalid".into(),
            curl: String::new(),
        },
    ] {
        let failure = adopt(
            fixture.host.path(),
            &fixture.manifest,
            invalid,
            &["missing".into()],
            true,
        );
        assert_eq!(
            failure.unwrap_err(),
            "source must be an absolute directory or HTTPS base URL with explicit curl"
        );
        assert_eq!(fs::read(&lock).unwrap(), original);
        assert_eq!(fs::read(&launcher).unwrap(), original_launcher);
    }
    for (names, expected) in [
        (vec!["alpha", "alpha"], "duplicate selected member"),
        (vec!["missing"], "unknown release member: missing"),
        (vec!["second", "first"], "unknown release member: second"),
        (vec!["absent", "absent"], "duplicate selected member"),
        (
            vec!["absent", "alpha", "alpha"],
            "duplicate selected member",
        ),
    ] {
        assert_eq!(select(&names, true).unwrap_err(), expected);
        assert_eq!(fs::read(&lock).unwrap(), original);
        assert_eq!(fs::read(&launcher).unwrap(), original_launcher);
    }
    // Only the launcher differs. Comparing the first entry alone would accept it.
    fs::write(&launcher, b"local settings").unwrap();
    assert_eq!(
        select(&["beta"], false).unwrap_err(),
        "existing adoption differs: .chrono-harness/install.sh; use --replace for an explicit update"
    );
    assert_eq!(fs::read(&launcher).unwrap(), b"local settings");
    assert_eq!(fs::read(&lock).unwrap(), original);
    select(&["beta"], true).unwrap();
    assert_eq!(fs::read(&launcher).unwrap(), original_launcher);
}

#[test]
fn adoption_reports_the_first_invalid_published_identity_before_writing_host_files() {
    let fixture = Fixture::new();
    let pristine: Value = serde_json::from_slice(&fs::read(&fixture.manifest).unwrap()).unwrap();
    for (field, invalid, expected) in [
        ("version", json!(".."), "invalid release name"),
        (
            "source_commit",
            json!("F".repeat(40)),
            "invalid release identity",
        ),
        (
            "source_tree",
            json!("a".repeat(39)),
            "invalid release identity",
        ),
        ("sha256", json!("G".repeat(64)), "invalid asset digest/size"),
        ("size", json!(0), "invalid asset digest/size"),
    ] {
        let mut manifest = pristine.clone();
        match field {
            "sha256" | "size" => manifest["platforms"][platform()]["alpha"][field] = invalid,
            _ => manifest[field] = invalid,
        }
        save(&fixture.manifest, &manifest);
        let error = adopt(
            fixture.host.path(),
            &fixture.manifest,
            Source::Directory {
                path: fixture.release.path().into(),
            },
            &["alpha".into()],
            false,
        )
        .unwrap_err();
        assert!(error.contains(expected), "{field}: {error}");
        assert!(
            !fixture
                .host
                .path()
                .join(".chrono-harness/distribution.json")
                .exists()
        );
    }
}

#[test]
fn install_update_repair_and_idempotence_preserve_unselected_tools() {
    let f = Fixture::new();
    f.adopt();
    fs::create_dir_all(f.binary("node").parent().unwrap()).unwrap();
    fs::write(f.binary("node"), "host SDK").unwrap();
    let report = install(f.host.path()).unwrap();
    assert_eq!(report["installed"].as_array().unwrap().len(), 2);
    assert_eq!(
        asset_command(f.binary("alpha")).output().unwrap().stdout,
        b"alpha-v1\n"
    );
    let first = fs::metadata(f.binary("alpha")).unwrap().modified().unwrap();
    install(f.host.path()).unwrap();
    assert_eq!(
        first,
        fs::metadata(f.binary("alpha")).unwrap().modified().unwrap()
    );
    let alpha = f.binary("alpha");
    let non_executable = fs::Permissions::from_mode(0o644);
    fs::set_permissions(&alpha, non_executable).unwrap();
    let old = fs::File::open(&alpha).unwrap();
    install(f.host.path()).unwrap();
    let repaired = fs::metadata(&alpha).unwrap();
    assert_ne!(repaired.ino(), old.metadata().unwrap().ino());
    assert_eq!(repaired.permissions().mode() & 0o777, 0o755);
    assert_eq!(
        fs::read(&alpha).unwrap(),
        include_bytes!("fixtures/alpha-v1.sh")
    );
    let good = fs::read(&alpha).unwrap();
    let mut damaged = good.clone();
    damaged[0] ^= 1;
    fs::write(&alpha, damaged).unwrap();
    assert_eq!(fs::metadata(&alpha).unwrap().mode() & 0o777, 0o755);
    let repaired = install(f.host.path()).unwrap();
    assert_eq!(fs::read(&alpha).unwrap(), good);
    let entry = repaired["installed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "alpha")
        .unwrap();
    assert_eq!(entry["sha256"], hex::encode(Sha256::digest(&good)));
    assert_eq!(entry["size"], good.len() as u64);
    fs::write(&alpha, "corrupt").unwrap();
    install(f.host.path()).unwrap();
    assert_eq!(fs::read(&alpha).unwrap(), good);
    f.changed_release();
    install(f.host.path()).unwrap();
    assert_eq!(
        asset_command(f.binary("beta")).output().unwrap().stdout,
        b"beta-v2\n"
    );
    assert_eq!(fs::read(f.binary("node")).unwrap(), b"host SDK");
}

#[test]
fn http_install_checks_selection_and_ownership_before_trusting_cached_bytes() {
    let host = tempdir().unwrap();
    let root = host.path().canonicalize().unwrap();
    symlink(
        env!("CARGO_BIN_EXE_distribution-transport-fixture"),
        root.join("mise"),
    )
    .unwrap();
    let digest = hex::encode(Sha256::digest(b"release"));
    let mut pin = String::from("[tools.\"http:sample\"]\nversion=\"2.0\"\n");
    for (key, suffix) in [
        ("macos-arm64", "macos-aarch64"),
        ("macos-x64", "macos-x86_64"),
        ("linux-arm64", "linux-aarch64"),
        ("linux-x64", "linux-x86_64"),
    ] {
        pin.push_str(&format!("[tools.\"http:sample\".platforms.{key}]\nurl=\"https://github.com/example/package/releases/download/v2.0/sample-{suffix}\"\nchecksum=\"sha256:{digest}\"\n"));
    }
    let config = root.join("pin.toml");
    fs::write(&config, &pin).unwrap();
    let directory = root.join("installs/http-sample/2.0");
    let executable = directory.join("sample");
    let record = json!({"source":{"path":config},"version":"2.0","install_path":directory});
    let selection = root.join("selection");
    let calls = root.join("calls");
    let expected = [
        json!(["mise", ["ls", "--current", "--json", "http:sample"]]),
        json!(["mise", ["install", "http:sample"]]),
        json!(["mise", ["which", "sample"]]),
    ];
    let invoke = |data: &str, extra: &[&str]| {
        fs::write(&calls, "").unwrap();
        Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
            .env_clear()
            .env("PATH", &root)
            .env("CHRONO_MISE_FIXTURE", &root)
            .env("MISE_DATA_DIR", data)
            .arg("install-http")
            .arg("--host-root")
            .arg(&root)
            .args([
                "--pin",
                "pin.toml",
                "--program",
                "sample",
                "--repository",
                "example/package",
                "--reserved",
                "reserved",
            ])
            .args(extra)
            .output()
            .unwrap()
    };
    let check = |data: &str, count: usize, error: Option<&str>| {
        let result = invoke(data, &[]);
        let observed: Vec<Value> = fs::read_to_string(&calls)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(observed, &expected[..count], "{result:?}");
        if let Some(reason) = error {
            assert_eq!(result.status.code(), Some(1), "{result:?}");
            assert!(result.stdout.is_empty());
            assert_eq!(
                result.stderr,
                format!("E_DISTRIBUTION: {reason}\n").as_bytes()
            );
        } else {
            assert_eq!(result.status.code(), Some(0), "{result:?}");
            assert!(result.stderr.is_empty());
            assert_eq!(
                serde_json::from_slice::<Value>(&result.stdout).unwrap(),
                json!({"installed":true,"path":executable,"program":"sample","version":"2.0","size":7,"sha256":digest})
            );
        }
    };
    fs::create_dir(root.join("reserved")).unwrap();
    symlink("reserved", root.join("alias")).unwrap();
    symlink("unused", root.join("broken")).unwrap();
    check("alias/not-yet-created", 0, Some("mise root is reserved"));
    check("broken/subdir", 0, Some("unresolvable symbolic link"));
    for bad in [json!([]), json!([record, record])] {
        save(&selection, &bad);
        check("unused/data", 1, Some("expected one selected mise version"));
    }
    let mut wrong = record.clone();
    wrong["install_path"] = json!("installs/http-sample/2.0");
    save(&selection, &json!([wrong]));
    check(
        "unused/data",
        1,
        Some("expected absolute mise install path"),
    );
    wrong["install_path"] = json!(root.join("reserved/http-sample/2.0"));
    save(&selection, &json!([wrong]));
    check(
        "unused/data",
        1,
        Some("unexpected asset source or installation directory"),
    );
    wrong = record.clone();
    wrong["version"] = json!("1.0");
    wrong["source"]["path"] = json!(root.join("absent.toml"));
    save(&selection, &json!([wrong]));
    check("unused/data", 1, Some("mise selected another pin"));
    let other = root.join("other.toml");
    fs::write(&other, &pin).unwrap();
    wrong = record.clone();
    wrong["source"]["path"] = json!(other);
    save(&selection, &json!([wrong]));
    check("unused/data", 1, Some("mise selected another pin"));
    save(&selection, &json!([record]));
    fs::write(&config, pin.replace("example/package", "other/package")).unwrap();
    check(
        "unused/data",
        1,
        Some("unexpected asset source or installation directory"),
    );
    assert!(!executable.exists());
    fs::write(&config, pin).unwrap();
    check("unused/data", 3, None);
    let duplicate = invoke("unused/data", &["--pin", "pin.toml"]);
    assert_eq!(duplicate.status.code(), Some(1));
    assert!(duplicate.stdout.is_empty());
    assert_eq!(
        duplicate.stderr,
        b"E_DISTRIBUTION: unknown/duplicate option: --pin\n"
    );
    assert!(fs::read(&calls).unwrap().is_empty());
    let original = fs::metadata(&executable).unwrap().ino();
    check("unused/data", 3, None);
    assert_eq!(fs::metadata(&executable).unwrap().ino(), original);
    let escaped = Some("selected executable escaped its component directory");
    // Keep the bytes and permissions correct while changing just the selected name.
    let outside = root.join("outside");
    fs::copy(&executable, &outside).unwrap();
    check("unused/data", 3, escaped);
    fs::remove_file(outside).unwrap();
    // The executable still has the expected canonical name. Only the original
    // destination now resolves elsewhere, after the installer's intervention.
    let alias = root.join("install-link");
    symlink("installs", &alias).unwrap();
    fs::create_dir_all(root.join("moved/http-sample/2.0")).unwrap();
    let mut redirected = record.clone();
    redirected["install_path"] = json!(alias.join("http-sample/2.0"));
    save(&selection, &json!([redirected]));
    check("unused/data", 3, escaped);
    assert_eq!(fs::read_link(&alias).unwrap(), Path::new("moved"));
    fs::remove_file(alias).unwrap();
    save(&selection, &json!([record]));
    fs::write(&executable, b"releasX").unwrap();
    check(
        "unused/data",
        3,
        Some("installed asset changed or its digest differs from the release pin"),
    );
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o644)).unwrap();
    check("unused/data", 3, Some("expected a regular executable"));
}

#[test]
fn installed_bytes_require_the_same_open_file_after_the_read() {
    use chrono_distribution::asset_identity::checked_install;
    use std::io::Read;
    let host = tempdir().unwrap();
    let path = host.path().join("sample");
    let replacement = host.path().join("replacement");
    fs::write(&path, b"release").unwrap();
    fs::copy(&path, &replacement).unwrap();
    let mut file = fs::File::open(&path).unwrap();
    let info = file.metadata().unwrap();
    let opened = (info.dev(), info.ino());
    let digest = hex::encode(Sha256::digest(b"release"));
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    let read = || Ok((hex::encode(Sha256::digest(&bytes)), bytes.len() as u64));
    let lookup = || {
        let now = fs::symlink_metadata(&path).unwrap();
        Ok((now.dev(), now.ino()))
    };
    assert_eq!(
        checked_install(opened, &digest, read(), lookup),
        Ok((digest.clone(), 7))
    );
    fs::rename(replacement, &path).unwrap();
    assert_eq!(bytes, fs::read(&path).unwrap());
    assert_ne!(opened, lookup().unwrap());
    assert_eq!(
        checked_install(opened, &digest, read(), lookup),
        Err("installed asset changed or its digest differs from the release pin".into())
    );
    assert_eq!(
        checked_install(opened, &digest, Err("read failed".into()), || panic!(
            "lookup after failed read"
        )),
        Err("read failed".into())
    );
    assert_eq!(
        checked_install(opened, &digest, read(), || Err("lookup failed".into())),
        Err("lookup failed".into())
    );
}

#[test]
fn corrupt_late_download_preserves_installed_binaries() {
    let f = Fixture::new();
    f.adopt();
    install(f.host.path()).unwrap();
    let old = fs::read(f.binary("alpha")).unwrap();
    let old_beta = fs::read(f.binary("beta")).unwrap();
    f.changed_release();
    fs::write(f.release.path().join(format!("beta-{}", platform())), "bad").unwrap();
    assert!(
        install(f.host.path())
            .unwrap_err()
            .contains("integrity mismatch")
    );
    assert_eq!(fs::read(f.binary("alpha")).unwrap(), old);
    assert_eq!(fs::read(f.binary("beta")).unwrap(), old_beta);
}

#[test]
fn manifest_tampering_and_wrong_version_never_install() {
    let f = Fixture::new();
    f.adopt();
    let mut bytes = fs::read(&f.manifest).unwrap();
    bytes.push(b' ');
    fs::write(&f.manifest, bytes).unwrap();
    assert!(
        install(f.host.path())
            .unwrap_err()
            .contains("integrity mismatch")
    );
    assert!(!f.binary("alpha").exists());
    let (hash, size) = file_identity(&f.manifest).unwrap();
    f.edit_lock(|v| {
        v["manifest"]["sha256"] = json!(hash);
        v["manifest"]["size"] = json!(size);
        v["version"] = json!("wrong");
    });
    assert!(
        install(f.host.path())
            .unwrap_err()
            .contains("version mismatch")
    );
}

#[test]
fn missing_platform_member_installer_or_duplicate_destination_rejected() {
    for case in 0..4 {
        let f = Fixture::new();
        f.adopt();
        f.edit_lock(|v| match case {
            0 => {
                let a = v["installers"][platform()].take();
                v["installers"] = json!({"other-platform":a});
            }
            1 => {
                v["install"]["missing"] = json!(".chrono-harness/bin/missing");
            }
            2 => {
                v["installers"][platform()]["sha256"] = json!("0".repeat(64));
            }
            _ => {
                v["install"]["beta"] = json!(".chrono-harness/bin/alpha");
            }
        });
        assert!(install(f.host.path()).is_err());
        assert!(!f.binary("alpha").exists());
    }
}

#[test]
fn escaping_and_symlink_destinations_are_rejected() {
    let f = Fixture::new();
    f.adopt();
    f.edit_lock(|v| v["install"]["alpha"] = json!(".chrono-harness/bin/../outside"));
    assert!(install(f.host.path()).is_err());
    f.edit_lock(|v| v["install"]["alpha"] = json!(".chrono-harness/bin/alpha"));
    let outside = tempdir().unwrap();
    symlink(outside.path(), f.host.path().join(".chrono-harness/bin")).unwrap();
    assert!(install(f.host.path()).unwrap_err().contains("symlink"));
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn ordinary_publish_failure_restores_the_previous_adoption() {
    let fixture = Fixture::new();
    fixture.adopt();
    let host = fixture.host.path();
    let lock = host.join(".chrono-harness/distribution.json");
    let original = fs::read(&lock).unwrap();
    let launcher = host.join(".chrono-harness/install.sh");
    fs::remove_file(&launcher).unwrap();
    fs::create_dir(&launcher).unwrap();

    let error = adopt(
        host,
        &fixture.manifest,
        Source::Directory {
            path: fixture.release.path().into(),
        },
        &["alpha".into()],
        true,
    )
    .unwrap_err();
    assert!(error.contains("destination is not a file"), "{error}");
    assert!(error.contains("rollback errors: []"), "{error}");
    assert_eq!(fs::read(lock).unwrap(), original);
    assert!(launcher.is_dir());
    let area = host.join(".chrono-harness/distribution-work");
    let recovery = Path::new(error.split_once("; recovery directory: ").unwrap().1);
    assert_eq!(recovery.parent(), Some(area.as_path()));
    let marker = recovery.join(".publishing");
    let gate = fs::metadata(area.join("gate")).unwrap();
    let published = fs::symlink_metadata(&marker).unwrap();
    assert_eq!((published.dev(), published.ino()), (gate.dev(), gate.ino()));
    assert!(!recovery.join(".prepared").exists());
    assert!(!recovery.join("backup-0").exists());
    let staged = recovery.join("launcher");
    let retained = fs::read(&staged).unwrap();
    let past = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    fs::File::open(recovery)
        .unwrap()
        .set_modified(past)
        .unwrap();
    run(&[
        "maintain".into(),
        "--host-root".into(),
        host.to_str().unwrap().into(),
        "--keep-seconds".into(),
        "1".into(),
    ])
    .unwrap();
    assert_eq!(fs::read(staged).unwrap(), retained);
    assert!(marker.is_file());
}

#[test]
fn adoption_is_explicit_and_preserves_customizations() {
    let f = Fixture::new();
    f.adopt();
    f.adopt();
    let path = f.host.path().join(".chrono-harness/install.sh");
    fs::write(&path, "custom").unwrap();
    assert!(
        adopt(
            f.host.path(),
            &f.manifest,
            Source::Directory {
                path: f.release.path().into()
            },
            &["alpha".into()],
            false
        )
        .unwrap_err()
        .contains("existing adoption differs")
    );
    assert_eq!(fs::read(path).unwrap(), b"custom");
}

#[test]
fn bootstrap_rejects_corrupt_installer_and_propagates_real_exit() {
    let f = Fixture::new();
    let path = f
        .release
        .path()
        .join(format!("chrono-distribution-{}", platform()));
    fs::write(&path, include_bytes!("fixtures/installer-exit-23.sh")).unwrap();
    let (hash, size) = file_identity(&path).unwrap();
    let mut r: Value = serde_json::from_slice(&fs::read(&f.manifest).unwrap()).unwrap();
    r["platforms"][platform()]["chrono-distribution"]["sha256"] = json!(hash);
    r["platforms"][platform()]["chrono-distribution"]["size"] = json!(size);
    save(&f.manifest, &r);
    f.adopt();
    let tools = shell_tools(f.host.path());
    let launch = || {
        bootstrap_command()
            .env("PATH", &tools)
            .env("TMPDIR", f.host.path())
            .arg(f.host.path().join(".chrono-harness/install.sh"))
            .arg("--host-root")
            .arg(f.host.path())
            .current_dir("/")
            .output()
            .unwrap()
    };
    assert_eq!(launch().status.code(), Some(23));
    fs::write(path, include_bytes!("fixtures/installer-ok.sh")).unwrap();
    let out = launch();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("integrity mismatch"));
}

#[test]
fn pack_and_assemble_bind_real_source_and_declared_members() {
    let repo = tempdir().unwrap();
    let out = tempdir().unwrap();
    let assets = tempdir().unwrap();
    let tools = tempdir().unwrap();
    let mock = tools.path().join("git");
    fs::copy(env!("CARGO_BIN_EXE_chrono-test-git-model"), &mock).unwrap();
    let pack = |arguments: &[String]| {
        Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
            .args(arguments)
            .env("PATH", tools.path())
            .output()
            .unwrap()
    };
    fs::write(repo.path().join("source"), "real input").unwrap();
    fs::create_dir(assets.path().join("built")).unwrap();
    fs::write(
        assets.path().join("built/installer"),
        include_bytes!("fixtures/installer-ok.sh"),
    )
    .unwrap();
    fs::set_permissions(
        assets.path().join("built/installer"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    save(
        &repo.path().join("plan.json"),
        &json!({"schema":"chrono-release-plan/v1","version":"v1-beta.1","assets":{"chrono-distribution":"built/installer"}}),
    );
    let packed = out.path().join("packed");
    let args = vec![
        "pack".into(),
        "--root".into(),
        repo.path().display().to_string(),
        "--asset-root".into(),
        assets.path().display().to_string(),
        "--plan".into(),
        repo.path().join("plan.json").display().to_string(),
        "--output".into(),
        packed.display().to_string(),
    ];
    let result = pack(&args);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let release: Release =
        serde_json::from_slice(&fs::read(packed.join("release.json")).unwrap()).unwrap();
    let installer = &release.platforms[&platform()]["chrono-distribution"];
    assert!(installer_fixture_identity(
        &installer.sha256,
        installer.size
    ));
    assert_eq!(release.source_commit, "a".repeat(40));
    assert_eq!(release.source_tree, "b".repeat(40));
    let combined = out.path().join("combined");
    run(&[
        "assemble".into(),
        "--source-dir".into(),
        packed.display().to_string(),
        "--input".into(),
        packed.display().to_string(),
        "--output".into(),
        combined.display().to_string(),
    ])
    .unwrap();
    assert_eq!(
        fs::read(packed.join("release.json")).unwrap(),
        fs::read(combined.join("release.json")).unwrap()
    );
    symlink(assets.path().join("built"), assets.path().join("linked")).unwrap();
    let checked_output = out.path().join("checked");
    let mut checked_args = args.clone();
    *checked_args.last_mut().unwrap() = checked_output.display().to_string();
    let package_member = |member: &str| {
        save(
            &repo.path().join("plan.json"),
            &json!({"schema":"chrono-release-plan/v1","version":"v1-beta.1","assets":{"chrono-distribution":member}}),
        );
        pack(&checked_args)
    };
    let normalized = package_member("built//./installer/");
    assert!(normalized.status.success(), "{:?}", normalized.stderr);
    assert_eq!(
        fs::read(checked_output.join(format!("chrono-distribution-{}", platform()))).unwrap(),
        fs::read(assets.path().join("built/installer")).unwrap()
    );
    fs::remove_dir_all(&checked_output).unwrap();
    for member in [
        "",
        "/built",
        "../built",
        "built/..",
        "./built",
        "built\\file",
        "linked/\n",
        "built/\r",
        "built/\0",
    ] {
        let failure = package_member(member);
        assert!(!failure.status.success());
        assert!(
            String::from_utf8_lossy(&failure.stderr)
                .contains(&format!("invalid relative path: {member:?}"))
        );
        assert!(!checked_output.exists());
    }
    let link_message = format!(
        "symlink path is not allowed: {}",
        assets.path().join("linked").display()
    );
    let prefix = assets.path().join("built/installer/child");
    let io_message = format!(
        "{}: {}",
        prefix.display(),
        fs::symlink_metadata(&prefix).unwrap_err()
    );
    for (member, expected) in [
        ("linked/installer", &link_message),
        ("linked/..", &link_message),
        ("built/installer/child/..", &io_message),
    ] {
        let failure = package_member(member);
        assert!(!failure.status.success());
        assert!(
            String::from_utf8_lossy(&failure.stderr).contains(expected),
            "{member}: {:?}",
            failure.stderr
        );
        assert!(!checked_output.exists());
    }
    fs::write(repo.path().join("source"), "dirty").unwrap();
    let mut dirty = args;
    *dirty.last_mut().unwrap() = out.path().join("dirty").display().to_string();
    let result = pack(&dirty);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("dirty"));
    fs::write(repo.path().join("source"), "real input").unwrap();
    for (scenario, reason) in [
        ("status-error", "status unavailable"),
        ("late-dirty", "release source changed while packaging"),
        ("moved", "release source changed while packaging"),
    ] {
        fs::write(repo.path().join("scenario"), scenario).unwrap();
        let failed = package_member("built/installer");
        assert!(!failed.status.success());
        assert!(
            String::from_utf8_lossy(&failed.stderr).contains(reason),
            "{scenario}: {:?}",
            failed.stderr
        );
        assert!(!checked_output.exists());
        let observed = repo.path().join("tree-read");
        assert_eq!(observed.exists(), scenario != "status-error");
        if observed.exists() {
            fs::remove_file(observed).unwrap();
        }
    }
}

#[test]
fn rejects_duplicate_json_members_unknown_cli_and_lock_contention() {
    assert!(
        run(&[
            "install".into(),
            "--host-root".into(),
            ".".into(),
            "--unknown".into(),
            "x".into()
        ])
        .is_err()
    );
    let f = Fixture::new();
    f.adopt();
    fs::write(
        f.host.path().join(".chrono-harness/.distribution-lock"),
        "busy",
    )
    .unwrap();
    assert!(
        install(f.host.path())
            .unwrap_err()
            .contains("installation lock")
    );
    fs::remove_file(f.host.path().join(".chrono-harness/.distribution-lock")).unwrap();
    let p = f.host.path().join(".chrono-harness/distribution.json");
    let bytes = fs::read_to_string(&p).unwrap();
    fs::write(&p, bytes.replacen('{', "{\"version\":\"v9\",", 1)).unwrap();
    assert!(install(f.host.path()).is_err());
}

#[test]
fn rejects_duplicate_release_tool_before_adopting_the_lock() {
    let f = Fixture::new();
    let manifest = fs::read_to_string(&f.manifest).unwrap();
    let release: Release = serde_json::from_str(&manifest).unwrap();
    let asset = serde_json::to_string(&release.platforms[&platform()]["alpha"]).unwrap();
    let key = "\"alpha\": ";
    let duplicate = manifest.replacen(key, &format!("{key}{asset},{key}"), 1);
    assert_ne!(duplicate, manifest);
    fs::write(&f.manifest, duplicate).unwrap();
    let error = adopt(
        f.host.path(),
        &f.manifest,
        Source::Directory {
            path: f.release.path().into(),
        },
        &["alpha".to_owned()],
        false,
    )
    .unwrap_err();
    assert!(error.contains("duplicate"), "{error}");
    assert!(
        !f.host
            .path()
            .join(".chrono-harness/distribution.json")
            .exists()
    );
}

#[test]
fn invalid_utf8_argument_reports_usage_without_running_a_command() {
    use std::os::unix::ffi::OsStrExt;
    let output = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
        .arg(std::ffi::OsStr::from_bytes(&[0xff]))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(
        std::str::from_utf8(&output.stderr).unwrap(),
        "E_USAGE: argument at argv index 1 must be valid UTF-8\n"
    );
}

#[test]
fn real_generated_bootstrap_installs_from_unrelated_cwd_and_spaced_host() {
    let fixture = Fixture::new();
    let installer = Path::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    assert!(installer.is_file(), "Cargo did not build the test CLI");
    let target = fixture
        .release
        .path()
        .join(format!("chrono-distribution-{}", platform()));
    fs::copy(installer, &target).unwrap();
    let (hash, size) = file_identity(&target).unwrap();
    let mut r: Value = serde_json::from_slice(&fs::read(&fixture.manifest).unwrap()).unwrap();
    r["platforms"][platform()]["chrono-distribution"]["sha256"] = json!(hash);
    r["platforms"][platform()]["chrono-distribution"]["size"] = json!(size);
    save(&fixture.manifest, &r);
    let host = fixture.host.path().join("host with spaces");
    fs::create_dir(&host).unwrap();
    adopt(
        &host,
        &fixture.manifest,
        Source::Directory {
            path: fixture.release.path().into(),
        },
        &["alpha".into(), "beta".into()],
        false,
    )
    .unwrap();
    let tools = shell_tools(fixture.host.path());
    let result = bootstrap_command()
        .env("PATH", &tools)
        .env("TMPDIR", fixture.host.path())
        .arg(host.join(".chrono-harness/install.sh"))
        .arg("--host-root")
        .arg(&host)
        .current_dir("/")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        asset_command(host.join(".chrono-harness/bin/alpha"))
            .output()
            .unwrap()
            .stdout,
        b"alpha-v1\n"
    );
    assert!(!host.join(".chrono-harness/state").exists());
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["schema"], "chrono-install-result/v1");
    assert_eq!(report["platform"], platform());
    assert_eq!(report["installed"].as_array().unwrap().len(), 2);
}

#[test]
fn assemble_rejects_different_sources_and_corrupt_members_without_output() {
    for fault in [
        "source/version mismatch",
        "integrity mismatch",
        "not a regular input file",
    ] {
        let f = Fixture::new();
        let second = Fixture::new();
        let output = tempdir().unwrap();
        let member = f.release.path().join(format!("alpha-{}", platform()));
        if fault == "not a regular input file" {
            fs::remove_file(&member).unwrap();
            fs::create_dir(&member).unwrap();
        } else if fault == "integrity mismatch" {
            fs::write(&member, "changed").unwrap();
        } else {
            let mut r: Value =
                serde_json::from_slice(&fs::read(&second.manifest).unwrap()).unwrap();
            r["source_commit"] = json!("3".repeat(40));
            save(&second.manifest, &r);
        }
        let target = output.path().join("release");
        let error = run(&[
            "assemble".into(),
            "--source-dir".into(),
            f.release.path().display().to_string(),
            "--input".into(),
            f.release.path().display().to_string(),
            "--input".into(),
            second.release.path().display().to_string(),
            "--output".into(),
            target.display().to_string(),
        ])
        .unwrap_err();
        assert!(error.contains(fault), "{error}");
        if member.is_dir() {
            assert_eq!(error, format!("{fault}: {}", member.display()));
        }
        assert!(!target.exists());
    }
}

#[test]
fn assembly_rejects_duplicate_platform_before_copy_and_mismatched_members_before_publish() {
    let first = Fixture::for_platform("linux-aarch64");
    for (key, fault) in [
        ("linux-aarch64", "duplicate platform: linux-aarch64"),
        ("macos-x86_64", "platform release members differ"),
    ] {
        let second = Fixture::for_platform(key);
        if key == "linux-aarch64" {
            // A second failure would mask the duplicate if staging ran first.
            fs::remove_file(second.release.path().join("alpha-linux-aarch64")).unwrap();
        } else {
            let mut r: Value =
                serde_json::from_slice(&fs::read(&second.manifest).unwrap()).unwrap();
            r["platforms"][key].as_object_mut().unwrap().remove("beta");
            save(&second.manifest, &r);
        }
        let target = first.host.path().join("combined");
        let result = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
            .arg("assemble")
            .arg("--source-dir")
            .arg(first.release.path())
            .arg("--input")
            .arg(first.release.path())
            .arg("--input")
            .arg(second.release.path())
            .arg("--output")
            .arg(&target)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert_eq!(
            result.stderr,
            format!("E_DISTRIBUTION: {fault}\n").as_bytes()
        );
        assert!(result.stdout.is_empty());
        assert_eq!(fs::read_dir(first.host.path()).unwrap().count(), 0);
    }
}

#[test]
fn assembly_promotion_preserves_input_bytes_and_requires_the_exact_input_version() {
    for mutation in ["none", "version", "corrupt", "unpaired"] {
        let f = Fixture::new();
        let output = tempdir().unwrap();
        let target = output.path().join("stable");
        let original = fs::read(&f.manifest).unwrap();
        if mutation == "corrupt" {
            fs::write(
                f.release.path().join(format!("alpha-{}", platform())),
                b"changed",
            )
            .unwrap();
        }
        let mut args = vec![
            "assemble".into(),
            "--input".into(),
            f.release.path().display().to_string(),
            "--source-dir".into(),
            f.release.path().display().to_string(),
            "--output".into(),
            target.display().to_string(),
            "--version".into(),
            "v0.1.0".into(),
        ];
        if mutation != "unpaired" {
            args.extend([
                "--from-version".into(),
                if mutation == "version" {
                    "v0.1.0-other"
                } else {
                    "v0.1.0-beta.1"
                }
                .into(),
            ]);
        }
        let result = run(&args);
        if mutation == "none" {
            let report = result.unwrap();
            assert_eq!(report["version"], "v0.1.0");
            for (field, file) in [("manifest", "release.json"), ("bootstrap", "install.sh")] {
                let bytes = fs::read(target.join(file)).unwrap();
                assert_eq!(
                    report[field],
                    json!({
                        "file": file, "size": bytes.len(), "sha256": hex::encode(Sha256::digest(&bytes))
                    })
                );
            }
            let promoted: Value =
                serde_json::from_slice(&fs::read(target.join("release.json")).unwrap()).unwrap();
            let input: Value = serde_json::from_slice(&original).unwrap();
            assert_eq!(promoted["version"], "v0.1.0");
            for key in ["source_commit", "source_tree", "platforms"] {
                assert_eq!(promoted[key], input[key]);
            }
            for name in ["alpha", "beta", "chrono-distribution"] {
                let file = format!("{name}-{}", platform());
                assert_eq!(
                    fs::read(target.join(&file)).unwrap(),
                    fs::read(f.release.path().join(file)).unwrap()
                );
            }
        } else {
            let error = result.unwrap_err();
            assert!(
                error.contains(match mutation {
                    "version" => "input version",
                    "corrupt" => "integrity mismatch",
                    _ => "together",
                }),
                "{mutation}: {error}"
            );
            assert!(!target.exists());
        }
        assert_eq!(fs::read(&f.manifest).unwrap(), original);
    }
}

#[cfg(test)]
fn real_installer(f: &Fixture) {
    bind_installer(f, &platform(), None);
}

#[cfg(test)]
fn bind_installer(f: &Fixture, key: &str, sample: Option<&[u8]>) {
    let installer = Path::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    let target = f.release.path().join(format!("chrono-distribution-{key}"));
    match sample {
        Some(bytes) => fs::write(&target, bytes).unwrap(),
        None => {
            fs::copy(installer, &target).unwrap();
        }
    }
    let (hash, size) = file_identity(&target).unwrap();
    let mut r: Value = serde_json::from_slice(&fs::read(&f.manifest).unwrap()).unwrap();
    r["platforms"][key]["chrono-distribution"]["sha256"] = json!(hash);
    r["platforms"][key]["chrono-distribution"]["size"] = json!(size);
    save(&f.manifest, &r);
}

#[test]
fn object_declarations_require_both_the_section_and_its_exact_payload() {
    let original = fs::read(env!("CARGO_BIN_EXE_chrono-distribution-test-cli")).unwrap();
    let section = if cfg!(target_os = "macos") {
        "__chrono_launch"
    } else {
        ".chrono_launch"
    };
    for needle in [section, "launch-release-v1"] {
        // These altered images are data for the object reader only.
        let mut bytes = original.clone();
        for offset in original
            .windows(needle.len())
            .enumerate()
            .filter_map(|(i, window)| (window == needle.as_bytes()).then_some(i))
        {
            bytes[offset + needle.len() - 1] = b'2';
        }
        assert!(bytes != original, "marker absent: {needle}");
        let f = Fixture::new();
        bind_installer(&f, &platform(), Some(&bytes));
        let target = f.host.path().join("package");
        run(&[
            "assemble".into(),
            "--input".into(),
            f.release.path().display().to_string(),
            "--output".into(),
            target.display().to_string(),
            "--source-dir".into(),
            f.release.path().display().to_string(),
        ])
        .unwrap();
        let script = fs::read_to_string(target.join("install.sh")).unwrap();
        assert!(!script.contains("launch-release-v1"));
        assert!(script.contains("    adopt_manifest\n    install_tools"));
    }
}

#[test]
fn mixed_assembly_keeps_platform_assets_and_dispatches_by_declaration() {
    const URL: &str = "https://release.example.invalid/v1/";
    const CURL: &str = env!("CARGO_BIN_EXE_distribution-transport-fixture");
    let local = platform();
    let other_key = if local.starts_with("macos-") {
        "linux-aarch64"
    } else {
        "macos-x86_64"
    };
    let mut keys = [local.as_str(), other_key];
    keys.sort();
    for (modern, legacy, https) in [
        (local.as_str(), other_key, false),
        (other_key, local.as_str(), true),
    ] {
        let new = Fixture::for_platform(modern);
        let old = Fixture::for_platform(legacy);
        bind_installer(&new, modern, None);
        let location = new.release.path().canonicalize().unwrap();
        let mut expected: Value =
            serde_json::from_slice(&fs::read(&new.manifest).unwrap()).unwrap();
        let other: Value = serde_json::from_slice(&fs::read(&old.manifest).unwrap()).unwrap();
        expected["platforms"][legacy] = other["platforms"][legacy].clone();
        let assemble = |a: &Fixture, b: &Fixture, out: &Path| {
            let mut args = vec![
                "assemble".into(),
                "--input".into(),
                a.release.path().display().to_string(),
                "--input".into(),
                b.release.path().display().to_string(),
                "--output".into(),
                out.display().to_string(),
            ];
            if https {
                args.extend([
                    "--base-url".into(),
                    URL.into(),
                    "--curl".into(),
                    CURL.into(),
                ]);
            } else {
                args.extend(["--source-dir".into(), location.display().to_string()]);
            }
            let report = run(&args).unwrap();
            assert_eq!(report["platforms"], json!(keys));
            assert_eq!(report["version"], expected["version"]);
            let manifest: Value =
                serde_json::from_slice(&fs::read(out.join("release.json")).unwrap()).unwrap();
            assert_eq!(manifest, expected);
            for (f, key) in [(&new, modern), (&old, legacy)] {
                for name in ["alpha", "beta", "chrono-distribution"] {
                    let file = format!("{name}-{key}");
                    assert!(
                        fs::read(out.join(&file)).unwrap()
                            == fs::read(f.release.path().join(file)).unwrap()
                    );
                }
            }
            assert_eq!(
                fs::metadata(out.join("install.sh")).unwrap().mode() & 0o777,
                0o755
            );
            report
        };
        let package = new.host.path().join("package");
        let reverse = old.host.path().join("reverse");
        let report = assemble(&new, &old, &package);
        assert_eq!(report, assemble(&old, &new, &reverse));
        for file in ["release.json", "install.sh"] {
            assert_eq!(
                fs::read(package.join(file)).unwrap(),
                fs::read(reverse.join(file)).unwrap()
            );
        }
        for name in ["alpha", "beta", "chrono-distribution"] {
            let file = format!("{name}-{legacy}");
            fs::copy(package.join(&file), location.join(file)).unwrap();
        }
        fs::copy(package.join("release.json"), location.join("release.json")).unwrap();
        let script = package.join("install.sh");
        let text = fs::read_to_string(&script).unwrap();
        assert!(text.contains(&format!("    case \"$platform\" in\n        '{modern}')\n")));
        let downloads = tempdir().unwrap();
        let root = new.host.path().canonicalize().unwrap();
        let tools = shell_tools(&root);
        if modern == local {
            // The mock interprets the pinned template. The unmodified local
            // CLI consumes the resulting handoff and the new lock itself.
            let host = tempdir().unwrap();
            for locked in [false, true] {
                let mut cmd = bootstrap_command();
                shell_environment(&mut cmd, &tools, downloads.path());
                if locked {
                    cmd.arg(host.path().join(".chrono-harness/install.sh"));
                } else {
                    cmd.arg(&script).args(["--tool", "alpha"]);
                }
                let out = cmd.arg("--host-root").arg(host.path()).output().unwrap();
                assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
                let reports: Vec<Value> = String::from_utf8(out.stdout)
                    .unwrap()
                    .lines()
                    .map(|line| serde_json::from_str(line).unwrap())
                    .collect();
                assert_eq!(reports.len(), if locked { 1 } else { 2 });
                if !locked {
                    assert_eq!(reports[0]["lock"], ".chrono-harness/distribution.json");
                    assert_eq!(reports[0]["bootstrap"], ".chrono-harness/install.sh");
                }
                let installed = reports.last().unwrap();
                assert_eq!(installed["schema"], "chrono-install-result/v1");
                assert_eq!(installed["platform"], local);
                assert_eq!(installed["manifest"], report["manifest"]);
                assert_eq!(installed["installed"].as_array().unwrap().len(), 1);
                assert_eq!(
                    fs::read(host.path().join(".chrono-harness/bin/alpha")).unwrap(),
                    include_bytes!("fixtures/alpha-v1.sh").as_slice()
                );
                assert!(!host.path().join(".chrono-harness/bin/beta").exists());
            }
        }
        let launch = |key: &str, entry: &Path| {
            let mut cmd = bootstrap_command();
            shell_environment(&mut cmd, &tools, downloads.path());
            cmd.arg(entry)
                .arg("--host-root")
                .arg(&root)
                .env("CHRONO_FIXTURE_PLATFORM", key)
                .env("CHRONO_FIXTURE_RELEASE", &location);
            cmd
        };
        let calls = |cmd: &mut Command, stage: &str, code: i32| {
            let result = cmd.env("CHRONO_FIXTURE_STOP", stage).output().unwrap();
            assert_eq!(result.status.code(), Some(code), "{result:?}");
            let diagnostic = if stage.is_empty() {
                String::new()
            } else {
                format!("stopped at {stage}\n")
            };
            assert_eq!(result.stderr, diagnostic.as_bytes());
            assert_eq!(fs::read_dir(downloads.path()).unwrap().count(), 0);
            String::from_utf8(result.stdout)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str::<(PathBuf, Vec<String>)>(line).unwrap())
                .collect::<Vec<_>>()
        };
        let install = json!(["install", "--host-root", root]);
        for (replace, explicit, stop, code) in [
            (false, false, "", 0),
            (true, false, "", 0),
            (false, true, "", 0),
            (true, true, "", 0),
            (true, true, "adopt", 23),
            (false, false, "install", 29),
        ] {
            let mut cmd = launch(legacy, &script);
            if explicit {
                cmd.args(["--tool", "beta", "--tool", "alpha"]);
            }
            if replace {
                cmd.arg("--replace");
            }
            let log = calls(&mut cmd, stop, code);
            assert_eq!(log.len(), if stop == "adopt" { 1 } else { 2 });
            let program = &log[0].0;
            assert_eq!(program.file_name().unwrap(), "chrono-distribution");
            let tmp = program.parent().unwrap();
            assert_eq!(tmp.parent(), Some(downloads.path()));
            let mut args = vec![
                "adopt".into(),
                "--host-root".into(),
                root.display().to_string(),
                "--manifest".into(),
                tmp.join("release.json").display().to_string(),
            ];
            if https {
                args.extend([
                    "--base-url".into(),
                    URL.into(),
                    "--curl".into(),
                    CURL.into(),
                ]);
            } else {
                args.extend(["--source-dir".into(), location.display().to_string()]);
            }
            if replace {
                args.push("--replace".into());
            }
            let selected: &[&str] = if explicit {
                &["beta", "alpha"]
            } else {
                &["alpha", "beta", "chrono-distribution"]
            };
            for tool in selected {
                args.extend(["--tool".into(), tool.to_string()]);
            }
            assert_eq!(log[0].1, args);
            if log.len() == 2 {
                assert_eq!(&log[1].0, program);
                assert_eq!(json!(log[1].1), install);
            }
        }
        let (digest, size) = file_identity(&package.join("release.json")).unwrap();
        for (stop, code) in [("", 0), ("launch-release-v1", 31)] {
            let log = calls(
                launch(modern, &script).args(["--tool", "beta", "--replace"]),
                stop,
                code,
            );
            assert_eq!(log.len(), 1);
            let tmp = log[0].0.parent().unwrap();
            assert_eq!(tmp.parent(), Some(downloads.path()));
            assert_eq!(
                json!(log[0].1),
                json!([
                    "launch-release-v1",
                    root,
                    tmp,
                    if https { "https" } else { "directory" },
                    if https {
                        URL
                    } else {
                        location.to_str().unwrap()
                    },
                    if https { CURL } else { "" },
                    digest,
                    size.to_string(),
                    "true",
                    "alpha beta chrono-distribution",
                    "beta"
                ])
            );
        }
        if https {
            assert!(
                calls(
                    launch(legacy, &script).env("CHRONO_FIXTURE_FAIL_MEMBER", "release.json"),
                    "",
                    37
                )
                .is_empty()
            );
        }
        adopt(
            &root,
            &package.join("release.json"),
            Source::Directory {
                path: location.clone(),
            },
            &["alpha".into()],
            false,
        )
        .unwrap();
        let bound = root.join(".chrono-harness/install.sh");
        for key in [modern, legacy] {
            let log = calls(&mut launch(key, &bound), "", 0);
            assert_eq!(log.len(), 1);
            assert_eq!(json!(log[0].1), install);
        }
        let mut broken = fs::read(location.join("release.json")).unwrap();
        broken[0] ^= 1;
        fs::write(location.join("release.json"), broken).unwrap();
        let failure = launch(legacy, &script).output().unwrap();
        assert_eq!(failure.status.code(), Some(1));
        assert!(failure.stdout.is_empty());
        let reason = String::from_utf8(failure.stderr).unwrap();
        assert!(
            reason.starts_with("E_DISTRIBUTION_BOOTSTRAP: integrity mismatch: ")
                && reason.ends_with("/release.json\n")
        );
        assert_eq!(fs::read_dir(downloads.path()).unwrap().count(), 0);
    }
}

#[test]
fn assembled_shell_installs_selected_tools_from_stdin_without_python_or_rust() {
    use std::process::Stdio;
    let f = Fixture::new();
    real_installer(&f);
    let output = tempdir().unwrap();
    let package = output.path().join("assembled");
    run(&[
        "assemble".into(),
        "--input".into(),
        f.release.path().display().to_string(),
        "--output".into(),
        package.display().to_string(),
        "--source-dir".into(),
        f.release.path().display().to_string(),
    ])
    .unwrap();
    let entry = fs::read_to_string(package.join("install.sh")).unwrap();
    assert!(entry.contains(r#""$installer" launch-release-v1"#));
    assert!(!entry.contains("adopt_manifest"));
    assert!(!entry.contains("install_tools"));
    fs::copy(package.join("release.json"), &f.manifest).unwrap();
    let host = f.host.path().join("host's $literal with spaces");
    fs::create_dir(&host).unwrap();
    let tools = shell_tools(output.path());
    let downloads = output.path().join("downloads");
    fs::create_dir(&downloads).unwrap();
    let launch = || {
        bootstrap_command()
            .args(["-s", "--", "--host-root"])
            .arg(&host)
            .args(["--tool", "alpha"])
            .stdin(Stdio::from(
                fs::File::open(package.join("install.sh")).unwrap(),
            ))
            .env("PATH", &tools)
            .env("TMPDIR", &downloads)
            .current_dir("/")
            .output()
            .unwrap()
    };
    for _ in 0..2 {
        let result = launch();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    assert!(host.join(".chrono-harness/bin/alpha").is_file());
    assert!(!host.join(".chrono-harness/bin/beta").exists());
    assert!(host.join(".chrono-harness/install.sh").is_file());
    assert!(!host.join(".chrono-harness/install.py").exists());
    let lock: Value =
        serde_json::from_slice(&fs::read(host.join(".chrono-harness/distribution.json")).unwrap())
            .unwrap();
    assert_eq!(lock["version"], "v0.1.0-beta.1");
    assert_eq!(lock["install"].as_object().unwrap().len(), 1);
}

#[test]
fn pinned_host_shell_rejects_lock_drift_and_bad_arguments() {
    let f = Fixture::new();
    real_installer(&f);
    f.adopt();
    let script = f.host.path().join(".chrono-harness/install.sh");
    let tools = shell_tools(f.host.path());
    let launch = |args: &[&str]| {
        bootstrap_command()
            .env("PATH", &tools)
            .env("TMPDIR", f.host.path())
            .arg(&script)
            .arg("--host-root")
            .arg(f.host.path())
            .args(args)
            .output()
            .unwrap()
    };
    for (args, diagnostic) in [
        (vec!["--unknown"], "unknown option: --unknown"),
        (vec!["--host-root"], "missing --host-root value"),
        (vec!["--host-root", ""], "missing --host-root value"),
        (vec!["--host-root", "."], "duplicate --host-root"),
        (vec!["--tool"], "--tool is only valid for release adoption"),
        (
            vec!["--replace", "--unknown"],
            "--replace is only valid for release adoption",
        ),
    ] {
        let result = launch(&args);
        assert_eq!(result.status.code(), Some(1));
        assert_eq!(
            String::from_utf8(result.stderr).unwrap().trim_end(),
            format!("E_DISTRIBUTION_BOOTSTRAP: {diagnostic}")
        );
        assert!(!f.binary("alpha").exists());
    }
    f.edit_lock(|l| l["version"] = json!("v0.1.0-beta.2"));
    let result = launch(&[]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("integrity mismatch"));
    assert!(!f.binary("alpha").exists());
}

#[test]
fn release_handoff_distinguishes_bootstrap_from_publication_errors() {
    let f = Fixture::new();
    let stage = tempdir().unwrap();
    let (digest, size) = file_identity(&f.manifest).unwrap();
    let mut args = vec![
        f.host.path().display().to_string(),
        stage.path().display().to_string(),
        "directory".into(),
        f.release.path().display().to_string(),
        String::new(),
        digest,
        size.to_string(),
        "false".into(),
        "alpha beta".into(),
        "missing".into(),
    ];
    let rejected = |args: &[String]| {
        let result = chrono_distribution::launch_release(args, |_| panic!("published after error"));
        assert!(
            !f.host
                .path()
                .join(".chrono-harness/distribution.json")
                .exists()
        );
        result.unwrap_err()
    };
    assert_eq!(
        rejected(&args[..8]),
        (
            1,
            Some("E_DISTRIBUTION_BOOTSTRAP: invalid release handoff".into())
        )
    );
    args[2] = "other".into();
    assert_eq!(
        rejected(&args),
        (
            1,
            Some("E_DISTRIBUTION_BOOTSTRAP: invalid release source".into())
        )
    );
    assert!(!stage.path().join("release.json").exists());
    args[2] = "directory".into();
    assert_eq!(
        rejected(&args),
        (
            1,
            Some("E_DISTRIBUTION: unknown release member: missing".into())
        )
    );
    assert_eq!(
        fs::read(stage.path().join("release.json")).unwrap(),
        fs::read(&f.manifest).unwrap()
    );

    // A failed report belongs to the step that succeeded. The adopted files
    // remain visible, but the next installation must never run.
    let stage = tempdir().unwrap();
    args[1] = stage.path().display().to_string();
    args.pop();
    let mut reports = Vec::new();
    let result = chrono_distribution::launch_release(&args, |report| {
        reports.push(report);
        Err("report failed".into())
    });
    assert_eq!(
        result,
        Err((1, Some("E_DISTRIBUTION: report failed".into())))
    );
    assert_eq!(
        reports,
        [
            json!({"version":"v0.1.0-beta.1","lock":".chrono-harness/distribution.json","bootstrap":".chrono-harness/install.sh"})
        ]
    );
    assert!(
        f.host
            .path()
            .join(".chrono-harness/distribution.json")
            .is_file()
    );
    assert!(f.host.path().join(".chrono-harness/install.sh").is_file());
    assert!(!f.binary("alpha").exists());
    assert!(!f.binary("beta").exists());
}

#[test]
fn native_release_rejects_failed_or_corrupt_manifest_before_adoption() {
    let f = Fixture::new();
    let (digest, size) = file_identity(&f.manifest).unwrap();
    let request = |expected_size: u64, failed: bool| {
        let stage = tempdir().unwrap();
        let manifest = stage.path().join("release.json");
        let mut command = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
        command
            .env_clear()
            .env("CHRONO_FIXTURE_RELEASE", f.release.path())
            .env("CHRONO_FIXTURE_MANIFEST", &manifest)
            .arg("launch-release-v1")
            .arg(f.host.path())
            .arg(stage.path())
            .args([
                "https",
                "https://release.example.invalid/v1/",
                env!("CARGO_BIN_EXE_distribution-transport-fixture"),
                &digest,
                &expected_size.to_string(),
                "false",
                "alpha",
            ]);
        if failed {
            command.env("CHRONO_FIXTURE_CURL_FAILURE", "37");
        }
        let result = command.output().unwrap();
        assert!(result.stdout.is_empty(), "{result:?}");
        if failed {
            assert_eq!(result.status.code(), Some(37), "{result:?}");
            assert!(result.stderr.is_empty());
            assert!(fs::read(manifest).unwrap().is_empty());
        } else {
            assert_eq!(result.status.code(), Some(1), "{result:?}");
            assert_eq!(
                result.stderr,
                format!(
                    "E_DISTRIBUTION_BOOTSTRAP: integrity mismatch: {}\n",
                    manifest.display()
                )
                .as_bytes()
            );
            assert_eq!(fs::read(manifest).unwrap(), fs::read(&f.manifest).unwrap());
        }
        assert_eq!(fs::read_dir(f.host.path()).unwrap().count(), 0);
    };
    request(size, true);
    request(size + 1, false);
    // Keep the JSON valid and exactly the original length. Only its digest changes.
    let mut bytes = fs::read(&f.manifest).unwrap();
    let index = bytes.iter().position(|&b| b == b' ').unwrap();
    bytes[index] = b'\t';
    fs::write(&f.manifest, bytes).unwrap();
    request(size, false);
}

#[test]
fn release_shell_checks_manifest_and_installer_before_adoption() {
    for corrupt_manifest in [false, true] {
        let f = Fixture::new();
        real_installer(&f);
        let out = tempdir().unwrap();
        let package = out.path().join("package");
        run(&[
            "assemble".into(),
            "--input".into(),
            f.release.path().display().to_string(),
            "--output".into(),
            package.display().to_string(),
            "--source-dir".into(),
            f.release.path().display().to_string(),
        ])
        .unwrap();
        fs::copy(package.join("release.json"), &f.manifest).unwrap();
        let path = if corrupt_manifest {
            f.manifest.clone()
        } else {
            f.release
                .path()
                .join(format!("chrono-distribution-{}", platform()))
        };
        fs::write(path, "corrupt").unwrap();
        let tools = shell_tools(f.host.path());
        let result = bootstrap_command()
            .env("PATH", &tools)
            .env("TMPDIR", f.host.path())
            .arg(package.join("install.sh"))
            .arg("--host-root")
            .arg(f.host.path())
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("integrity mismatch"));
        assert!(
            !f.host
                .path()
                .join(".chrono-harness/distribution.json")
                .exists()
        );
    }
}

#[test]
fn https_shell_uses_bound_transport_and_cleans_failed_downloads() {
    let f = Fixture::new();
    real_installer(&f);
    let out = tempdir().unwrap();
    let package = out.path().join("package");
    run(&[
        "assemble".into(),
        "--input".into(),
        f.release.path().display().to_string(),
        "--output".into(),
        package.display().to_string(),
        "--base-url".into(),
        "https://release.example.invalid/v1/".into(),
        "--curl".into(),
        env!("CARGO_BIN_EXE_distribution-transport-fixture").into(),
    ])
    .unwrap();
    fs::copy(package.join("release.json"), &f.manifest).unwrap();
    let downloads = out.path().join("downloads");
    fs::create_dir(&downloads).unwrap();
    let tools = shell_tools(f.host.path());
    let leases = out.path().join("leases");
    let launch = |fail: bool, directory: bool| {
        let mut command = bootstrap_command();
        shell_environment(&mut command, &tools, &downloads);
        command
            .arg(package.join("install.sh"))
            .arg("--host-root")
            .arg(f.host.path())
            .env("CHRONO_FIXTURE_RELEASE", f.release.path())
            .env("CHRONO_FIXTURE_LEASE_LOG", &leases)
            .env("TMPDIR", &downloads);
        if directory {
            command.env("CHRONO_FIXTURE_DIRECTORY", "1");
        }
        if fail {
            command.env("CHRONO_FIXTURE_CURL_FAILURE", "37");
        }
        command.output().unwrap()
    };
    let failed = launch(true, false);
    assert_eq!(failed.status.code(), Some(37));
    assert_eq!(fs::read_dir(&downloads).unwrap().count(), 0);
    assert!(
        !f.host
            .path()
            .join(".chrono-harness/distribution.json")
            .exists()
    );
    assert!(!leases.exists());
    let directory = launch(false, true);
    assert!(!directory.status.success());
    let error = String::from_utf8_lossy(&directory.stderr);
    assert!(
        error.contains("not a regular input file: ") && error.contains("/release.json"),
        "{error}"
    );
    assert_eq!(
        fs::read_to_string(&leases).unwrap(),
        "release.json true true\n"
    );
    assert!(!f.binary("alpha").exists());
    assert_eq!(fs::read_dir(&downloads).unwrap().count(), 0);
    let result = launch(false, false);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(fs::read_dir(&downloads).unwrap().count(), 0);
    assert!(f.binary("alpha").is_file());
    assert!(f.binary("beta").is_file());
    assert!(f.binary("chrono-distribution").is_file());
    let platform = platform();
    assert_eq!(
        fs::read_to_string(leases).unwrap(),
        format!(
            "release.json true true\nrelease.json true true\nalpha-{platform} true true\nbeta-{platform} true true\nchrono-distribution-{platform} true true\n"
        )
    );
}

#[test]
fn release_shell_requires_explicit_replacement_and_preserves_host_customization() {
    let f = Fixture::new();
    real_installer(&f);
    let out = tempdir().unwrap();
    let package = out.path().join("package");
    run(&[
        "assemble".into(),
        "--input".into(),
        f.release.path().display().to_string(),
        "--output".into(),
        package.display().to_string(),
        "--source-dir".into(),
        f.release.path().display().to_string(),
    ])
    .unwrap();
    fs::copy(package.join("release.json"), &f.manifest).unwrap();
    f.adopt();
    let path = f.host.path().join(".chrono-harness/install.sh");
    fs::write(&path, "host customization").unwrap();
    let tools = shell_tools(f.host.path());
    let launch = |replace: bool| {
        let mut c = bootstrap_command();
        shell_environment(&mut c, &tools, f.host.path());
        c.arg(package.join("install.sh"))
            .arg("--host-root")
            .arg(f.host.path());
        if replace {
            c.arg("--replace");
        }
        c.output().unwrap()
    };
    let rejected = launch(false);
    assert!(!rejected.status.success());
    assert_eq!(fs::read(&path).unwrap(), b"host customization");
    let result = launch(true);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_ne!(fs::read(&path).unwrap(), b"host customization");
    assert!(f.binary("alpha").is_file());
}

#[test]
fn interpreter_mock_rejects_unknown_template_and_installed_asset_bytes() {
    let directory = tempdir().unwrap();
    let script = directory.path().join("unknown.sh");
    fs::write(&script, include_bytes!("fixtures/unknown-asset.sh")).unwrap();
    let unknown = bootstrap_command()
        .arg(&script)
        .env("TMPDIR", directory.path())
        .output()
        .unwrap();
    assert_eq!(unknown.status.code(), Some(1));
    assert!(unknown.stdout.is_empty());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("unknown launcher prefix"));
    let asset = asset_command(script).output().unwrap();
    assert_eq!(asset.status.code(), Some(93));
    assert!(asset.stdout.is_empty());
    assert_eq!(asset.stderr, b"unknown distribution asset fixture bytes\n");
}

#[test]
fn installer_maintains_only_its_expired_released_stages() {
    use std::time::{Duration, SystemTime};
    let f = Fixture::new();
    f.adopt();
    let host = f.host.path();
    let area = host.join(".chrono-harness/distribution-work");
    let gate = area.join("gate");
    let marker = host.join(".chrono-harness/.distribution-lock");
    let maintain = |keep: &str| {
        run(&[
            "maintain".into(),
            "--host-root".into(),
            host.to_str().unwrap().into(),
            "--keep-seconds".into(),
            keep.into(),
        ])
    };
    let past = SystemTime::now() - Duration::from_secs(3600);
    let stage = |name: &str, marker_name: &str| {
        let path = area.join(name);
        fs::create_dir(&path).unwrap();
        if !marker_name.is_empty() {
            fs::hard_link(&gate, path.join(marker_name)).unwrap();
        }
        fs::write(path.join("payload-0"), b"downloaded bytes").unwrap();
        fs::File::open(&path).unwrap().set_modified(past).unwrap();
        path
    };
    let working = stage("stage-0123456789abcdef", ".prepared");
    let recovery = stage("stage-fedcba9876543210", ".publishing");
    let saved = recovery.join("backup-0");
    fs::write(&saved, b"previous installed bytes").unwrap();
    fs::File::open(&recovery)
        .unwrap()
        .set_modified(past)
        .unwrap();
    let unknown = stage("stage-AAAAAAAAAAAAAAAA", "");
    let foreign = stage("stage-CCCCCCCCCCCCCCCC", "");
    fs::write(foreign.join(".prepared"), b"other owner").unwrap();
    fs::File::open(&foreign)
        .unwrap()
        .set_modified(past)
        .unwrap();
    let alias = area.join("stage-DDDDDDDDDDDDDDDD");
    std::os::unix::fs::symlink(&working, &alias).unwrap();
    let changed = stage("stage-BBBBBBBBBBBBBBBB", ".prepared");
    fs::write(changed.join("foreign"), b"independently owned").unwrap();
    let link_stage = stage("stage-FFFFFFFFFFFFFFFF", ".prepared");
    symlink(&saved, link_stage.join("payload-1")).unwrap();
    fs::File::open(&link_stage)
        .unwrap()
        .set_modified(past)
        .unwrap();
    fs::File::open(&changed)
        .unwrap()
        .set_modified(past)
        .unwrap();
    let copy = fs::read(working.join("payload-0")).unwrap();
    let reader = fs::File::open(&working).unwrap();
    reader.lock_shared().unwrap();
    assert!(maintain("0").is_err());
    assert_eq!(maintain("1").unwrap()["removed"], 0);
    assert_eq!(fs::read(working.join("payload-0")).unwrap(), copy);
    reader.unlock().unwrap();
    drop(reader);
    assert_eq!(maintain("7200").unwrap()["removed"], 0);
    fs::hard_link(&gate, &marker).unwrap();
    install(host).unwrap();
    assert!(!marker.exists());
    assert_eq!(maintain("1").unwrap()["removed"], 1);
    assert!(!working.exists());
    assert_eq!(copy, b"downloaded bytes");
    assert_eq!(fs::read(&saved).unwrap(), b"previous installed bytes");
    assert_eq!(fs::read_link(alias).unwrap(), working);
    assert_eq!(fs::read(foreign.join(".prepared")).unwrap(), b"other owner");
    for preserved in [&unknown, &foreign, &changed, &link_stage] {
        assert_eq!(fs::read(preserved.join("payload-0")).unwrap(), copy);
    }
    assert_eq!(fs::read_link(link_stage.join("payload-1")).unwrap(), saved);
    assert_eq!(
        fs::read(changed.join("foreign")).unwrap(),
        b"independently owned"
    );
    assert!(recovery.is_dir() && unknown.is_dir() && changed.is_dir());
    let active = fs::File::open(&gate).unwrap();
    active.lock().unwrap();
    let waiting = stage("stage-EEEEEEEEEEEEEEEE", ".prepared");
    fs::hard_link(&gate, &marker).unwrap();
    assert!(install(host).unwrap_err().contains("installation lock"));
    assert_eq!(maintain("1").unwrap()["removed"], 0);
    assert_eq!(fs::read(waiting.join("payload-0")).unwrap(), copy);
    assert!(marker.exists());
    // A concurrent fork can share this open file description until exec.
    // Keep a duplicate so that closing one handle cannot stand in for unlock.
    let duplicate = active.try_clone().unwrap();
    drop(active);
    assert_eq!(maintain("1").unwrap()["removed"], 0);
    assert_eq!(fs::read(waiting.join("payload-0")).unwrap(), copy);
    assert!(marker.exists());
    duplicate.unlock().unwrap();
    assert_eq!(maintain("1").unwrap()["removed"], 1);
    assert!(!waiting.exists() && !marker.exists());
    drop(duplicate);

    fs::write(&marker, b"another owner").unwrap();
    assert!(
        install(host)
            .unwrap_err()
            .contains("existing owner unknown")
    );
    assert_eq!(maintain("1").unwrap()["removed"], 0);
    assert_eq!(fs::read(&marker).unwrap(), b"another owner");
    fs::remove_file(&gate).unwrap();
    assert_eq!(maintain("1").unwrap()["removed"], 0);
    assert_eq!(fs::read(&marker).unwrap(), b"another owner");
}

#[test]
fn download_refreshes_expired_redirects_and_keeps_verified_destinations() {
    let data = br#"{"schema": "asset-v1"}"#;
    let expected = hex::encode(Sha256::digest(data));
    for (responses, mode, good_identity, accepted, attempts) in [
        ("618 200", "--sha256", true, true, 2),
        ("618 618 200", "--expected-json", true, true, 3),
        ("618 618 618", "--sha256", true, false, 3),
        ("404", "--sha256", true, false, 1),
        ("618 partial", "--sha256", true, false, 2),
        ("618 200", "--sha256", false, false, 2),
        ("200", "--expected-json", false, false, 1),
    ] {
        let directory = tempdir().unwrap();
        let dest = directory.path().join("verified");
        let json = directory.path().join("expected.json");
        fs::write(directory.path().join("body"), data).unwrap();
        fs::write(directory.path().join("responses"), responses).unwrap();
        fs::write(&dest, b"previous verified bytes").unwrap();
        fs::write(
            &json,
            if good_identity {
                r#"{"schema":"asset-v1"}"#
            } else {
                "{}"
            },
        )
        .unwrap();
        let wrong = "0".repeat(64);
        let identity = if mode == "--expected-json" {
            json.to_str().unwrap()
        } else if good_identity {
            &expected
        } else {
            &wrong
        };
        let result = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
            .args([
                "fetch-release",
                "--repository",
                "example/project",
                "--tag",
                "v1",
                "--asset",
                "input.json",
                "--output",
                dest.to_str().unwrap(),
                mode,
                identity,
                "--curl",
                env!("CARGO_BIN_EXE_distribution-transport-fixture"),
            ])
            .env("CHRONO_FIXTURE_ASSET_REQUESTS", directory.path())
            .output()
            .unwrap();
        assert_eq!(
            result.status.success(),
            accepted,
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            fs::read_to_string(directory.path().join("calls"))
                .unwrap()
                .lines()
                .count(),
            attempts
        );
        assert_eq!(
            fs::read(dest).unwrap(),
            if accepted {
                &data[..]
            } else {
                b"previous verified bytes"
            }
        );
    }
}

#[test]
fn published_fetch_verifies_the_selected_bytes_before_replacing_the_destination() {
    let payload = b"archive\x1b[31m";
    let digest = format!("sha256:{}", hex::encode(Sha256::digest(payload)));
    let fixture = env!("CARGO_BIN_EXE_distribution-transport-fixture");
    for (case, expected_calls, accepted) in [
        ("present", "metadata assets download verify", true),
        ("legacy", "metadata assets download verify", true),
        ("draft", "metadata", false),
        ("other-tag", "metadata", false),
        ("missing", "metadata assets", false),
        ("ambiguous", "metadata assets", false),
        ("incomplete", "metadata assets", false),
        ("metadata", "metadata", false),
        ("download", "metadata assets download", false),
        ("size", "metadata assets download", false),
        ("digest", "metadata assets download", false),
        ("algorithm", "metadata assets download", false),
        ("verify", "metadata assets download verify", false),
    ] {
        let temp = tempdir().unwrap();
        let dir = temp.path();
        symlink(fixture, dir.join("gh")).unwrap();
        let metadata = json!({"id":123, "draft":case == "draft", "tag_name": if case == "other-tag" { "v2" } else { "v1" }});
        let mut asset = json!({"id":456, "state":"uploaded", "name":"pack.zip", "digest":digest, "size":payload.len()});
        match case {
            "legacy" => {
                asset.as_object_mut().unwrap().remove("digest");
            }
            "incomplete" => asset["state"] = json!("starter"),
            "size" => asset["size"] = json!(payload.len() + 1),
            "digest" => asset["digest"] = json!(format!("sha256:{}", "a".repeat(64))),
            "algorithm" => asset["digest"] = json!("md5:abc"),
            "missing" => asset["name"] = json!("other.zip"),
            _ => (),
        }
        let first = if case == "ambiguous" {
            json!([asset])
        } else {
            json!([])
        };
        fs::write(dir.join("metadata"), metadata.to_string()).unwrap();
        fs::write(dir.join("assets"), json!([first, [asset]]).to_string()).unwrap();
        fs::write(dir.join("payload"), payload).unwrap();
        let dest = dir.join("destination");
        fs::write(&dest, b"previous verified bytes").unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
            .args([
                "fetch-published",
                "--repository",
                "example/project",
                "--tag",
                "v1",
                "--asset",
                "pack.zip",
                "--output",
            ])
            .arg(&dest)
            .args(["--", fixture, "verify-contents", "expected manifest"])
            .env("PATH", dir)
            .env("CHRONO_FIXTURE_PUBLISHED", dir)
            .env("CHRONO_FIXTURE_FAIL", case)
            .output()
            .unwrap();
        assert_eq!(
            output.status.success(),
            accepted,
            "{case}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            fs::read_to_string(dir.join("calls"))
                .unwrap()
                .lines()
                .collect::<Vec<_>>()
                .join(" "),
            expected_calls,
            "{case}"
        );
        assert_eq!(
            fs::read(dest).unwrap(),
            if accepted {
                payload.as_slice()
            } else {
                b"previous verified bytes"
            },
            "{case}"
        );
    }
}

#[cfg(test)]
#[test]
fn mise_request_root_selects_the_packaged_plan_and_preserves_the_host() {
    let stage = tempdir().unwrap();
    let host = stage.path().join("caller");
    let package = stage.path().join("installer with spaces");
    fs::create_dir(&host).unwrap();
    fs::create_dir(&package).unwrap();
    let member = "request.json";
    fs::write(host.join(member), b"caller data").unwrap();
    save(
        &package.join(member),
        &json!({"selection":"receipt","bind_registered":false,
            "tools":[{"command":"tool","repository":"example/tool","selector":"pinned"}],
            "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}}),
    );
    let invoke = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
            .current_dir(stage.path())
            .args(["install-mise", "--host-root", "caller"])
            .args(arguments)
            .env("CHRONO_TOOL_CHANNEL", "invalid!")
            .env("PATH", stage.path())
            .output()
            .unwrap()
    };
    let old = invoke(&["--request", member]);
    assert_eq!(old.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&old.stderr).contains("expected value"));
    let packaged = |member: &str| {
        invoke(&[
            "--request-root",
            "installer with spaces",
            "--request",
            member,
        ])
    };
    let invalid_channel = packaged(member);
    assert_eq!(invalid_channel.status.code(), Some(1));
    assert_eq!(invalid_channel.stderr, b"Invalid CHRONO_TOOL_CHANNEL.\n");
    assert!(invalid_channel.stdout.is_empty());
    symlink(host.join(member), package.join("linked.json")).unwrap();
    for (member, error) in [
        ("../caller/request.json", "invalid relative path"),
        ("linked.json", "symlink path is not allowed"),
    ] {
        let result = packaged(member);
        assert_eq!(result.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&result.stderr).contains(error));
    }
    assert_eq!(fs::read_dir(&host).unwrap().count(), 1);
    assert_eq!(fs::read(host.join(member)).unwrap(), b"caller data");
}

#[test]
fn foreign_installation_preserves_the_first_missing_source_before_channel_selection() {
    let stage = tempdir().unwrap();
    let owner = stage.path().join("owner");
    let host = stage.path().join("caller");
    let package = owner.join("installer");
    fs::create_dir_all(&package).unwrap();
    fs::create_dir(&host).unwrap();
    save(
        &package.join("request.json"),
        &json!({
            "selection":"receipt", "bind_registered":false,
            "tools":[{"command":"tool","repository":"example/tool","selector":"pinned"}],
            "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""},
            "foreign_startup":{
                "installed_request":"installer/request.json",
                "sources":[{"path":"policy.sh","line":5},{"path":"target.sh","line":6}]
            }
        }),
    );
    let public_entry = "linked installer.sh";
    let invoke = |cwd: &Path| {
        Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
            .current_dir(cwd)
            .args(["install-mise", "--host-root", ".", "--request-root"])
            .arg(&package)
            .args(["--request", "request.json"])
            .env("CHRONO_TOOL_CHANNEL", "invalid!")
            .env("CHRONO_PUBLIC_SH_ENTRY", public_entry)
            .env("PATH", stage.path())
            .output()
            .unwrap()
    };
    let invalid_channel = b"Invalid CHRONO_TOOL_CHANNEL.\n";
    assert_eq!(invoke(&owner).stderr, invalid_channel);
    for (file, line) in [("policy.sh", 5), ("target.sh", 6)] {
        let before = fs::read_dir(&host).unwrap().count();
        let result = invoke(&host);
        let (code, error) = if cfg!(target_os = "macos") {
            (
                1,
                format!("{public_entry}: line {line}: ./{file}: No such file or directory\n"),
            )
        } else {
            (
                2,
                format!("{public_entry}: {line}: .: cannot open ./{file}: No such file\n"),
            )
        };
        assert_eq!(result.status.code(), Some(code));
        assert_eq!(result.stderr, error.as_bytes());
        assert!(result.stdout.is_empty());
        assert_eq!(fs::read_dir(&host).unwrap().count(), before);
        fs::write(host.join(file), b"").unwrap();
    }
    let both = invoke(&host);
    assert_eq!(both.status.code(), Some(1));
    assert_eq!(both.stderr, invalid_channel);
    // Empty plans still source a foreign request before taking the plain
    // install path. A bad channel is irrelevant on that path.
    let request = package.join("request.json");
    let mut plan: Value = serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
    plan["tools"] = json!([]);
    save(&request, &plan);
    let caller = host.canonicalize().unwrap();
    let calls = caller.join("calls");
    symlink(
        env!("CARGO_BIN_EXE_distribution-transport-fixture"),
        stage.path().join("mise"),
    )
    .unwrap();
    let mut plain = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    plain
        .args(["install-mise", "--host-root"])
        .arg(&caller)
        .arg("--request-root")
        .arg(&package)
        .args(["--request", "request.json"])
        .env("PATH", stage.path())
        .env("CHRONO_TOOL_CHANNEL", "invalid!")
        .env("CHRONO_PUBLIC_SH_ENTRY", public_entry)
        .env("CHRONO_MISE_FIXTURE", &caller);
    fs::remove_file(caller.join("policy.sh")).unwrap();
    let denied = plain.output().unwrap();
    assert_eq!(
        denied.status.code(),
        Some(if cfg!(target_os = "macos") { 1 } else { 2 })
    );
    assert!(String::from_utf8_lossy(&denied.stderr).contains("./policy.sh"));
    assert!(!calls.exists());
    fs::write(caller.join("policy.sh"), b"").unwrap();
    let installed = plain.output().unwrap();
    assert!(installed.status.success(), "{installed:?}");
    assert!(installed.stdout.is_empty() && installed.stderr.is_empty());
    assert_eq!(
        fs::read_to_string(calls).unwrap(),
        "[\"mise\",[\"install\"]]\n"
    );
}

#[cfg(test)]
#[test]
fn mise_install_verifies_the_actual_file_before_replacing_the_old_selection() {
    let stage = tempdir().unwrap();
    let root = stage.path().join("host with spaces");
    let config = root.join(".config/mise/conf.d");
    let selection = root.join(".chrono-harness/state/tool-selection");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&selection).unwrap();
    let receipt = selection.join("versions.toml");
    let old = b"# retain the previous selection\n";
    fs::write(&receipt, old).unwrap();
    let fake = stage.path().join("mise");
    symlink(env!("CARGO_BIN_EXE_distribution-transport-fixture"), &fake).unwrap();
    let target = stage.path().join("fixture");
    let bytes = b"actual verified installation";
    let digest = hex::encode(Sha256::digest(bytes));
    let pin = format!(
        "[tools.\"http:fixture\"]\nversion=\"1.2.3\"\n[tools.\"http:fixture\".platforms]\nlinux-x64={{checksum=\"sha256:{digest}\"}}\nmacos-arm64={{checksum=\"sha256:{digest}\"}}\n"
    );
    fs::write(config.join("chrono-harness.toml"), &pin).unwrap();
    let request = ".chrono-harness/request.json";
    save(
        &root.join(request),
        &json!({"selection":"receipt","bind_registered":false,
        "tools":[{"command":"fixture","repository":"example/fixture","selector":"pinned"}],
        "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}}),
    );
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    cmd.args(["install-mise", "--host-root"])
        .arg(&root)
        .args(["--request", request])
        .env_remove("CHRONO_TOOL_CHANNEL")
        .env_remove("CHRONO_CI_FIXED_PINS")
        .env("PATH", stage.path())
        .env("CHRONO_MISE_FIXTURE", stage.path());
    fs::write(&target, b"wrong").unwrap();
    let result = cmd.output().unwrap();
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert_eq!(
        result.stderr,
        format!("SHA-256 mismatch for {}\n", target.display()).as_bytes()
    );
    assert_eq!(fs::read(&receipt).unwrap(), old);
    let result = cmd.env("CHRONO_FAIL_MISE", "yes").output().unwrap();
    assert_eq!(result.status.code(), Some(9), "{result:?}");
    assert_eq!(result.stderr, b"fixture install failed\n");
    assert_eq!(fs::read(&receipt).unwrap(), old);
    fs::write(&target, bytes).unwrap();
    let result = cmd.env_remove("CHRONO_FAIL_MISE").output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(result.stdout.is_empty() && result.stderr.is_empty());
    assert!(!receipt.exists());
    assert_eq!(fs::read_dir(&config).unwrap().count(), 1);

    let mut plan: Value = serde_json::from_slice(&fs::read(root.join(request)).unwrap()).unwrap();
    plan["bind_receipt_inputs"] = json!(true);
    save(&root.join(request), &plan);
    fs::write(&receipt, old).unwrap();
    let result = cmd.output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(!receipt.exists(), "empty receipt must stay empty");
}

#[cfg(test)]
#[test]
fn mise_ci_recipe_binds_only_the_verified_file_and_preserves_the_receipt_on_rejection() {
    let stage = tempdir().unwrap();
    let root = stage.path().join("host");
    let config = root.join(".config/mise/conf.d");
    let state = root.join(".chrono-harness");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&state).unwrap();
    let payload = stage.path().join("fixture");
    fs::write(&payload, b"verified").unwrap();
    let digest = hex::encode(Sha256::digest(b"verified"));
    let other = "0".repeat(64);
    let (linux, mac) = if cfg!(target_os = "macos") {
        (&other, &digest)
    } else {
        (&digest, &other)
    };
    let fixed = stage.path().join("fixed tools.toml");
    fs::write(&fixed,format!("[tools.\"http:fixture\"]\nversion=\"1.2.3\"\n[tools.\"http:fixture\".platforms]\nlinux-x64={{checksum=\"sha256:{linux}\"}}\nmacos-arm64={{checksum=\"sha256:{mac}\"}}\n")).unwrap();
    let legacy = config.join("zz-chrono-harness-resolved.toml");
    fs::write(&legacy, b"old projection").unwrap();
    let package = stage.path().join("packaged installer");
    fs::create_dir(&package).unwrap();
    save(
        &state.join("config.json"),
        &json!({"tools":[{"program":".chrono-harness/bin/fixture"}]}),
    );
    save(
        &package.join("request.json"),
        &json!({"tools":[{"command":"fixture","repository":"example/fixture","selector":"preview"}],
        "selection":"receipt","bind_registered":true,"resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}}),
    );
    symlink(
        env!("CARGO_BIN_EXE_distribution-transport-fixture"),
        stage.path().join("mise"),
    )
    .unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    cmd.args(["install-mise", "--host-root"])
        .arg(&root)
        .arg("--request-root")
        .arg(&package)
        .args(["--request", "request.json"])
        .env_remove("CHRONO_TOOL_CHANNEL")
        .env("CHRONO_CI_FIXED_PINS", &fixed)
        .env("PATH", stage.path())
        .env("CHRONO_MISE_FIXTURE", stage.path());
    let result = cmd.output().unwrap();
    assert!(result.status.success(), "{result:?}");
    let receipt = state.join("state/tool-selection/versions.toml");
    let expected = format!("fixture = [\"1.2.3\", \"sha256:{linux}\", \"sha256:{mac}\"]\n");
    assert_eq!(fs::read_to_string(&receipt).unwrap(), expected);
    assert_eq!(fs::read_dir(&package).unwrap().count(), 1);
    assert_eq!(fs::read_link(state.join("bin/fixture")).unwrap(), payload);
    assert!(!legacy.exists());
    // A shell substitution removes every final LF but leaves embedded bytes intact.
    use std::os::unix::ffi::OsStrExt;
    // APFS requires a UTF-8 filename. Linux also exercises a non-UTF-8 byte.
    let name: &[u8] = if cfg!(target_os = "linux") {
        b"raw\xff\nname\r"
    } else {
        b"raw\nname\r"
    };
    let raw = stage.path().join(std::ffi::OsStr::from_bytes(name));
    fs::write(&raw, b"verified").unwrap();
    let mut observed = raw.clone().into_os_string();
    observed.push("\n\n");
    let result = cmd.env("FIXTURE_WHICH_OUTPUT", observed).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(result.stdout.is_empty() && result.stderr.is_empty());
    assert_eq!(fs::read_link(state.join("bin/fixture")).unwrap(), raw);
    assert_eq!(fs::read_to_string(&receipt).unwrap(), expected);
    cmd.env_remove("FIXTURE_WHICH_OUTPUT");
    for name in ["..x", ".z", "z", ".a", "a"] {
        fs::write(receipt.with_file_name(name), b"host-owned").unwrap();
    }
    for name in ["a", "z", ".a", ".z", "..x"] {
        let extra = receipt.with_file_name(name);
        let result = cmd.output().unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert_eq!(
            result.stderr,
            format!(
                "Unexpected installation data entry: {}\n",
                extra.canonicalize().unwrap().display()
            )
            .as_bytes()
        );
        assert_eq!(fs::read_to_string(&receipt).unwrap(), expected);
        assert_eq!(fs::read(&extra).unwrap(), b"host-owned");
        fs::remove_file(extra).unwrap();
    }
    let calls = stage.path().join("calls");
    let before = fs::read(&calls).unwrap();
    let result = cmd
        .env("CHRONO_TOOL_CHANNEL", "v1.2.3\nbad")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert_eq!(result.stderr, b"Invalid CHRONO_TOOL_CHANNEL.\n");
    assert_eq!(fs::read(&calls).unwrap(), before);
}

#[test]
fn mise_validates_target_types_before_following_links_or_installing() {
    let stage = tempdir().unwrap();
    let root = stage.path().canonicalize().unwrap();
    let config = root.join(".config/mise/conf.d");
    let state = root.join(".chrono-harness/state");
    let selection = state.join("tool-selection");
    let legacy = config.join("zz-chrono-harness-resolved.toml");
    let receipt = selection.join("versions.toml");
    let external = root.join("external");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&selection).unwrap();
    fs::write(&external, b"untouched").unwrap();
    symlink(&external, &legacy).unwrap();
    symlink(&external, &receipt).unwrap();
    symlink(
        env!("CARGO_BIN_EXE_distribution-transport-fixture"),
        root.join("mise"),
    )
    .unwrap();
    let run = |mode: &str, reason: &str, path: &Path| {
        save(
            &root.join("request.json"),
            &json!({
                "selection":mode, "bind_registered":false,
                "tools":[{"command":"fixture","repository":"example/fixture","selector":"pinned"}],
                "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}
            }),
        );
        let log = root.join("calls");
        fs::write(&log, "").unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
            .args(["install-mise", "--host-root"])
            .arg(&root)
            .args(["--request", "request.json"])
            .env_clear()
            .env("PATH", &root)
            .env("CHRONO_MISE_FIXTURE", &root)
            .env("FIXTURE_DISABLED", r#"["http:fixture"]"#)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(
            output.stderr,
            format!("Expected {reason}: {}\n", path.display()).as_bytes()
        );
        assert_eq!(
            fs::read_to_string(log).unwrap(),
            "[\"mise\",[\"settings\",\"get\",\"disable_tools\"]]\n"
        );
        assert_eq!(fs::read(&external).unwrap(), b"untouched");
    };
    let file = "a regular installation selection";
    let directory = "an installation state directory";
    run("receipt", file, &legacy);
    fs::remove_file(&legacy).unwrap();
    run("receipt", file, &receipt);
    fs::remove_file(&receipt).unwrap();
    fs::create_dir(&receipt).unwrap();
    run("receipt", file, &receipt);
    let saved = root.join("saved");
    fs::rename(&state, &saved).unwrap();
    symlink(&saved, &state).unwrap();
    fs::create_dir(&legacy).unwrap();
    run("receipt", directory, &state);
    run("mise-overlay", file, &legacy);
    fs::remove_file(&state).unwrap();
    fs::write(&state, b"host-owned").unwrap();
    run("receipt", directory, &state);
    assert_eq!(fs::read(&state).unwrap(), b"host-owned");
}

#[test]
fn mise_receipt_tracks_the_installed_request_and_pins_until_publication() {
    let stage = tempdir().unwrap();
    let root = stage.path().join("host");
    let config = root.join(".config/mise/conf.d");
    let package = stage.path().join("packaged installer");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&package).unwrap();
    let request = package.join("request.json");
    let plan = json!({
        "tools":[{"command":"fixture","repository":"example/fixture","selector":"v1.2.3"}],
        "selection":"receipt", "bind_registered":false, "bind_receipt_inputs":true,
        "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}
    });
    save(&request, &plan);
    let pins = config.join("chrono-harness.toml");
    let digest = hex::encode(Sha256::digest(b"fixture"));
    fs::write(stage.path().join("fixture"), b"fixture").unwrap();
    fs::write(&pins, format!(
        "[tools.\"http:fixture\"]\nversion=\"1.2.3\"\nbin=\"fixture\"\n[tools.\"http:fixture\".platforms]\n\
         linux-x64={{url=\"https://github.com/example/fixture/releases/download/v1.2.3/fixture-linux-x86_64\",checksum=\"sha256:{digest}\"}}\n\
         macos-arm64={{url=\"https://github.com/example/fixture/releases/download/v1.2.3/fixture-macos-aarch64\",checksum=\"sha256:{digest}\"}}\n"
    )).unwrap();
    symlink(
        env!("CARGO_BIN_EXE_distribution-transport-fixture"),
        stage.path().join("mise"),
    )
    .unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    cmd.args(["install-mise", "--host-root"])
        .arg(&root)
        .arg("--request-root")
        .arg(&package)
        .args(["--request", "request.json"])
        .env_remove("CHRONO_TOOL_CHANNEL")
        .env_remove("CHRONO_CI_FIXED_PINS")
        .env("PATH", stage.path())
        .env("CHRONO_MISE_FIXTURE", stage.path());
    let receipt = root.join(".chrono-harness/state/tool-selection/versions.toml");
    let expected = format!(
        "fixture = [\"1.2.3\", \"sha256:{digest}\", \"sha256:{digest}\"]\n\
         _chrono_pins_sha256 = \"{}\"\n_chrono_request_sha256 = \"{}\"\n",
        file_identity(&pins).unwrap().0,
        file_identity(&request).unwrap().0,
    );
    let result = cmd.output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(fs::read_to_string(&receipt).unwrap(), expected);
    for path in [&pins, &request] {
        let original = fs::read(path).unwrap();
        fs::write(&receipt, b"previous selection").unwrap();
        let result = cmd.env("CHRONO_CHANGE_MISE_INPUT", path).output().unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert_eq!(
            result.stderr,
            b"Installation inputs changed before publication.\n"
        );
        assert_eq!(fs::read(&receipt).unwrap(), b"previous selection");
        fs::write(path, original).unwrap();
    }
    let original = fs::read(&request).unwrap();
    let result = cmd
        .env("FIXTURE_DISABLED", r#"["http:fixture"]"#)
        .env("CHRONO_CHANGE_MISE_INPUT", &request)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert_eq!(
        result.stderr,
        b"Installation inputs changed before publication.\n"
    );
    assert_eq!(fs::read(&receipt).unwrap(), b"previous selection");
    fs::write(&request, original).unwrap();
    let result = cmd.env_remove("CHRONO_CHANGE_MISE_INPUT").output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(!receipt.exists());
    let result = cmd.env_remove("FIXTURE_DISABLED").output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(fs::read_to_string(&receipt).unwrap(), expected);
}

#[cfg(test)]
#[test]
fn receipt_keys_and_fixed_table_follow_the_request() {
    let stage = tempdir().unwrap();
    let base = stage.path();
    let host = base.join("host");
    let config = host.join(".config/mise/conf.d");
    let receipt = host.join(".chrono-harness/state/tool-selection/versions.toml");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(receipt.parent().unwrap()).unwrap();
    let pins = config.join("chrono-harness.toml");
    let fixed = base.join("CI fixed.toml");
    let request = host.join("request.json");
    for cmd in ["mise", "grep"] {
        symlink(
            env!("CARGO_BIN_EXE_distribution-transport-fixture"),
            base.join(cmd),
        )
        .unwrap();
    }
    let mut failures = Vec::new();
    for (name, ignore, duplicate, expected) in [
        ("fixture", false, false, Some("8.3.1")),
        ("fixture", true, false, Some("1.2.3")),
        ("a.b", false, false, Some("8.3.1")),
        ("fixture", false, true, None),
        ("_chrono_pins_sha256", false, false, None),
        ("_chrono_request_sha256", false, false, None),
    ] {
        let tool = json!({"command":name,"repository":"example/project","selector":"v1.2.3"});
        let tools = vec![tool; if duplicate { 2 } else { 1 }];
        save(
            &request,
            &json!({"selection":"receipt","bind_registered":false,
            "bind_receipt_inputs":true,"ignore_ci_fixed_pins":ignore,
            "command_lines":{"fixed_table":39},"tools":tools,
            "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}}),
        );
        fs::write(base.join(name), name).unwrap();
        let digest = hex::encode(Sha256::digest(name.as_bytes()));
        let url = format!("https://github.com/example/project/releases/download/v1.2.3/{name}");
        let recipe = format!(
            "[tools.\"http:{name}\"]\nversion=\"1.2.3\"\nbin=\"{name}\"\n[tools.\"http:{name}\".platforms]\nlinux-x64={{url=\"{url}-linux-x86_64\",checksum=\"sha256:{digest}\"}}\nmacos-arm64={{url=\"{url}-macos-aarch64\",checksum=\"sha256:{digest}\"}}\n"
        );
        fs::write(&pins, &recipe).unwrap();
        fs::write(&fixed, recipe.replace("1.2.3", "8.3.1")).unwrap();
        fs::write(&receipt, "previous").unwrap();
        fs::write(base.join("calls"), "").unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
            .args(["install-mise", "--host-root"])
            .arg(&host)
            .args(["--request", "request.json"])
            .env_remove("CHRONO_TOOL_CHANNEL")
            .env("CHRONO_CI_FIXED_PINS", &fixed)
            .env("PATH", base)
            .env("CHRONO_MISE_FIXTURE", base)
            .output()
            .unwrap();
        let calls = fs::read_to_string(base.join("calls")).unwrap();
        let data = fs::read_to_string(&receipt).unwrap();
        let valid = if let Some(version) = expected {
            let key = if name == "a.b" { "\"a.b\"" } else { name };
            let row = format!(
                "{key} = [\"{version}\", \"sha256:{digest}\", \"sha256:{digest}\"]\n_chrono_pins_sha256 = \"{}\"\n_chrono_request_sha256 = \"{}\"\n",
                file_identity(&pins).unwrap().0,
                file_identity(&request).unwrap().0
            );
            out.status.success()
                && data == row
                && toml::from_str::<toml::Table>(&data).unwrap()[name][0].as_str() == Some(version)
                && calls.matches("[\"grep\",").count() == usize::from(!ignore)
                && calls.contains(&format!("http:{name}@{version}"))
        } else {
            out.status.code() == Some(1)
                && data == "previous"
                && !calls.contains("\"install\"")
                && out.stderr == format!("Conflicting receipt key: {name}\n").as_bytes()
        };
        if !valid {
            failures.push((name, ignore, duplicate, out, data, calls));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[cfg(test)]
#[test]
fn installer_selects_platform_bytes_and_stops_before_partial_publication() {
    let stage = tempdir().unwrap();
    let base = stage.path();
    let host = base.join("host");
    let config = host.join(".config/mise/conf.d");
    let receipt = host.join(".chrono-harness/state/tool-selection/versions.toml");
    let legacy = config.join("zz-chrono-harness-resolved.toml");
    let pins = config.join("chrono-harness.toml");
    let request = host.join("request.json");
    let log = base.join("calls");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(receipt.parent().unwrap()).unwrap();
    let fixture = Path::new(env!("CARGO_BIN_EXE_distribution-transport-fixture"));
    let (seed, _) = file_identity(fixture).unwrap();
    for cmd in ["uname", "mise", "curl", "gh"] {
        symlink(fixture, base.join(cmd)).unwrap();
    }
    let digest = |s: &str| format!("sha256:{}", hex::encode(Sha256::digest(s.as_bytes())));
    let mut table = String::new();
    for (name, version) in [("fixture", "1.2.3"), ("profile", "2.0.0")] {
        let linux = digest(&format!("{name}-linux"));
        let mac = digest(&format!("{name}-mac"));
        let row = format!(
            "[tools.\"http:{name}\"]\nversion=\"{version}\"\n[tools.\"http:{name}\".platforms]\nlinux-x64={{checksum=\"{linux}\"}}\nmacos-arm64={{checksum=\"{mac}\"}}\n"
        );
        table.push_str(&row);
        fs::write(
            base.join(format!("{name}.toml")),
            row.replace(version, "VERSION"),
        )
        .unwrap();
    }
    for (system, arch, current, other, asset, os) in [
        (
            "Linux",
            "x86_64",
            "linux-x64",
            "macos-arm64",
            "linux-x86_64",
            "linux",
        ),
        (
            "Darwin",
            "arm64",
            "macos-arm64",
            "linux-x64",
            "macos-aarch64",
            "mac",
        ),
    ] {
        for name in ["fixture", "profile"] {
            fs::write(base.join(name), format!("{name}-{os}")).unwrap();
        }
        let failed = format!("tools.\"http:profile\".platforms.{other}.checksum");
        for case in [
            "fixed",
            "other-error",
            "missing-current",
            "pinned",
            "overlay",
            "seed-error",
        ] {
            let overlay = matches!(case, "overlay" | "seed-error");
            let fixed = !overlay && case != "pinned";
            let correct = (os == "linux") != (case == "seed-error");
            let wrong = "0".repeat(64);
            let (linux, mac) = if correct {
                (&seed, &wrong)
            } else {
                (&wrong, &seed)
            };
            let mut plan = json!({
                "selection":if overlay {"mise-overlay"} else {"receipt"},
                "bind_registered":false,
                "tools":[{"command":"fixture","repository":"example/project","selector":"v1.2.3"},
                    {"command":"profile","repository":"example/project","selector":if case=="pinned" {"pinned"} else {"stable"}}],
                "command_lines":{"platform":10,"version":20,"checksum":21,"other_checksum":22},
                "resolver":{"version":"1.2.3","linux_sha256":linux,"macos_sha256":mac}
            });
            if case == "missing-current" {
                plan["command_lines"] = json!({"platform":10});
                let (first, second) = table.split_once("[tools.\"http:profile\"]").unwrap();
                fs::write(
                    &pins,
                    format!(
                        "{first}[tools.\"http:profile\"]{}",
                        second.replace(current, "absent")
                    ),
                )
                .unwrap();
            } else {
                fs::write(&pins, &table).unwrap();
            }
            save(&request, &plan);
            fs::write(&log, "").unwrap();
            fs::write(&receipt, "previous").unwrap();
            fs::write(&legacy, "old overlay").unwrap();
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
            cmd.args(["install-mise", "--host-root"])
                .arg(&host)
                .args(["--request", "request.json"])
                .env_remove("CHRONO_TOOL_CHANNEL")
                .env_remove("CHRONO_CI_FIXED_PINS")
                .env_remove("GH_TOKEN")
                .env_remove("GITHUB_TOKEN")
                .env("PATH", base)
                .env("CHRONO_MISE_FIXTURE", base)
                .env("FIXTURE_UNAME_S", system)
                .env("FIXTURE_UNAME_M", arch);
            if fixed {
                cmd.env("CHRONO_CI_FIXED_PINS", &pins);
            }
            if matches!(case, "other-error" | "pinned" | "overlay") {
                cmd.env("FIXTURE_FAIL_FIELD", &failed);
            }
            let out = cmd.output().unwrap();
            let calls: Vec<(String, Vec<String>)> = fs::read_to_string(&log)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            let fields: Vec<_> = calls
                .iter()
                .filter(|(n, a)| n == "mise" && a[0] == "config")
                .map(|(_, a)| a[4].as_str())
                .collect();
            if overlay || case == "pinned" {
                let urls: Vec<_> = calls
                    .iter()
                    .filter(|(n, _)| n == "curl")
                    .map(|(_, a)| a[9].split('?').next().unwrap())
                    .collect();
                assert_eq!(
                    urls,
                    [format!(
                        "https://github.com/chrono-harness/chrono-harness-host-release/releases/download/v1.2.3/chrono-host-release-{asset}"
                    )]
                );
            }
            if matches!(case, "other-error" | "missing-current" | "seed-error") {
                assert_eq!(
                    out.status.code(),
                    Some(if case == "other-error" { 13 } else { 1 }),
                    "{case} {out:?}"
                );
                if case == "other-error" {
                    assert_eq!(out.stderr, b"config read failed\n");
                    assert_eq!(fields.last(), Some(&failed.as_str()));
                    assert_eq!(fields.len(), 6);
                } else if case == "missing-current" {
                    assert_eq!(
                        out.stderr,
                        format!("missing checksum for http:profile on {current}\n").as_bytes()
                    );
                    assert!(fields.is_empty());
                } else {
                    assert!(String::from_utf8_lossy(&out.stderr).contains("SHA-256 mismatch"));
                    assert!(
                        calls
                            .iter()
                            .all(|(n, _)| n != "gh" && n != "chrono-host-release")
                    );
                }
                assert!(
                    calls
                        .iter()
                        .all(|(_, args)| args.iter().all(|s| s != "install" && s != "which"))
                );
                assert_eq!(fs::read(&receipt).unwrap(), b"previous");
                assert_eq!(fs::read(&legacy).unwrap(), b"old overlay");
                continue;
            }
            assert!(out.status.success(), "{case} {out:?} {calls:?}");
            let installs: Vec<_> = calls
                .iter()
                .filter(|(n, a)| n == "mise" && a.get(2).is_some_and(|s| s == "install"))
                .map(|(_, a)| &a[3..])
                .collect();
            assert_eq!(
                installs,
                vec![vec!["http:fixture@1.2.3", "http:profile@2.0.0"], vec![]]
            );
            let mut expected = vec![];
            for name in ["fixture", "profile"] {
                let key = format!("tools.\"http:{name}\"");
                expected.push(format!("{key}.version"));
                expected.push(format!("{key}.platforms.{current}.checksum"));
                if !overlay && (name == "fixture" || case != "pinned") {
                    expected.push(format!("{key}.platforms.{other}.checksum"));
                }
            }
            assert_eq!(fields, expected);
            if overlay {
                assert_eq!(fs::read(&receipt).unwrap(), b"previous");
                assert_eq!(fs::read_to_string(&legacy).unwrap(), table);
            } else {
                let data =
                    toml::from_str::<toml::Table>(&fs::read_to_string(&receipt).unwrap()).unwrap();
                assert_eq!(data.len(), if case == "pinned" { 1 } else { 2 });
                for (name, version) in [("fixture", "1.2.3"), ("profile", "2.0.0")] {
                    if name == "profile" && case == "pinned" {
                        assert!(!data.contains_key(name));
                        continue;
                    }
                    let triple = data[name]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|s| s.as_str().unwrap())
                        .collect::<Vec<_>>();
                    assert_eq!(
                        triple,
                        [
                            version,
                            &digest(&format!("{name}-linux")),
                            &digest(&format!("{name}-mac"))
                        ]
                    );
                }
            }
        }
    }
}

#[cfg(test)]
fn host_utility_fixtures(directory: &Path) {
    let fixture = env!("CARGO_BIN_EXE_distribution-transport-fixture");
    for name in [
        "uname",
        "mktemp",
        "rm",
        "mkdir",
        "chmod",
        "mv",
        "ln",
        "sha256sum",
        "cat",
    ] {
        symlink(fixture, directory.join(name)).unwrap();
    }
}

#[cfg(test)]
#[test]
fn dynamic_pages_are_scoped_to_the_full_repository() {
    let stage = tempdir().unwrap();
    let base = stage.path();
    let host = base.join("host");
    let receipt = host.join(".chrono-harness/state/tool-selection/versions.toml");
    fs::create_dir_all(receipt.parent().unwrap()).unwrap();
    fs::create_dir_all(host.join(".config/mise/conf.d")).unwrap();
    let fixture = Path::new(env!("CARGO_BIN_EXE_distribution-transport-fixture"));
    let (seed, _) = file_identity(fixture).unwrap();
    host_utility_fixtures(base);
    for name in ["curl", "mise"] {
        symlink(fixture, base.join(name)).unwrap();
    }
    for name in ["fixture", "profile"] {
        fs::write(base.join(name), name).unwrap();
        let digest = hex::encode(Sha256::digest(name.as_bytes()));
        fs::write(base.join(format!("{name}.toml")),format!("[tools.\"http:{name}\"]\nversion=\"VERSION\"\n[tools.\"http:{name}\".platforms]\nlinux-x64={{checksum=\"sha256:{digest}\"}}\nmacos-arm64={{checksum=\"sha256:{digest}\"}}\n")).unwrap();
    }
    let mut outcomes = Vec::new();
    for mode in ["receipt", "host-receipt"] {
        let calls = base.join("calls");
        fs::write(&calls, "").unwrap();
        fs::write(&receipt, b"old receipt").unwrap();
        save(
            &host.join("request.json"),
            &json!({"selection":mode,"bind_registered":false,"tools":[
            {"command":"fixture","repository":"example/project","selector":"v1.2.3"},
            {"command":"profile","repository":"other/project","selector":"preview"}],
            "resolver":{"version":"1.2.3","linux_sha256":seed,"macos_sha256":seed}}),
        );
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
        cmd.args(["install-mise", "--host-root"])
            .arg(&host)
            .args(["--request", "request.json"])
            .env_clear()
            .env("PATH", base)
            .env("CHRONO_MISE_FIXTURE", base);
        let result = cmd.output().unwrap();
        let log: Vec<(String, Vec<String>)> = fs::read_to_string(&calls)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let requests = log
            .iter()
            .filter_map(|(_, args)| {
                if args.get(1).is_some_and(|k| k == "--download-pages") {
                    Some(args[2].clone())
                } else {
                    args.last()?
                        .strip_prefix("https://api.github.com/repos/")?
                        .split_once("/releases?")
                        .map(|(repo, _)| repo.to_owned())
                }
            })
            .collect::<Vec<_>>();
        let expected = if mode == "receipt" {
            vec!["example/project", "other/project"]
        } else {
            vec![
                "example/project",
                "example/project",
                "other/project",
                "other/project",
            ]
        };
        if result.status.success() {
            assert!(result.stderr.is_empty());
            assert_eq!(requests, expected);
            let selection = fs::read_to_string(&receipt).unwrap();
            assert!(
                selection.contains("fixture = [\"1.2.3\"")
                    && selection.contains("profile = [\"2.1.0-alpha.1\"")
            );
        } else {
            assert_eq!(fs::read(&receipt).unwrap(), b"old receipt");
        }
        outcomes.push((mode, result, requests));
        fs::write(&calls, "").unwrap();
        fs::write(&receipt, b"previous").unwrap();
        let denied = cmd.env("FIXTURE_OTHER_FAIL", "1").output().unwrap();
        assert_eq!(denied.status.code(), Some(22), "{denied:?}");
        assert_eq!(fs::read(&receipt).unwrap(), b"previous");
        let trace: Vec<(String, Vec<String>)> = fs::read_to_string(&calls)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(
            trace
                .iter()
                .filter(|(_, args)| args.iter().any(|a| a == "--fresh-mise-tool"))
                .count(),
            1
        );
        assert!(
            trace
                .iter()
                .all(|(cmd, args)| cmd != "mise" || !args.iter().any(|a| a == "install"))
        );
    }
    assert!(
        outcomes.iter().all(|(_, out, _)| out.status.success()),
        "{outcomes:?}"
    );
}

#[cfg(test)]
#[test]
fn mise_channels_reuse_pages_preserve_receipts_and_support_previous_overlays() {
    let stage = tempdir().unwrap();
    let root = stage.path().join("host with spaces");
    let config = root.join(".config/mise/conf.d");
    let harness = root.join(".chrono-harness");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&harness).unwrap();
    let model = Path::new(env!("CARGO_BIN_EXE_distribution-transport-fixture"));
    for name in ["mise", "curl"] {
        symlink(model, stage.path().join(name)).unwrap();
    }
    let (seed, _) = file_identity(model).unwrap();
    let recipe = |name: &str, version: &str| {
        let digest = hex::encode(Sha256::digest(name.as_bytes()));
        format!(
            "[tools.\"http:{name}\"]\nversion=\"{version}\"\n[tools.\"http:{name}\".platforms]\nlinux-x64={{checksum=\"sha256:{digest}\"}}\nmacos-arm64={{checksum=\"sha256:{digest}\"}}\n"
        )
    };
    for name in ["fixture", "profile"] {
        fs::write(stage.path().join(name), name).unwrap();
        fs::write(
            stage.path().join(format!("{name}.toml")),
            recipe(name, "VERSION"),
        )
        .unwrap();
    }
    let request = harness.join("request.json");
    let mut plan = json!({"selection":"receipt","bind_registered":false,"tools":[
        {"command":"fixture","repository":"example/project","selector":"v1.2.3"},
        {"command":"profile","repository":"example/project","selector":"preview"}],
        "resolver":{"version":"1.2.3","linux_sha256":seed,"macos_sha256":seed}});
    save(&request, &plan);
    let receipt = harness.join("state/tool-selection/versions.toml");
    let legacy = config.join("zz-chrono-harness-resolved.toml");
    let logs = stage.path().join("calls");
    let run = |envs: &[(&str, &str)], status| {
        fs::write(&logs, b"").unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
            .args(["install-mise", "--host-root"])
            .arg(&root)
            .args(["--request", ".chrono-harness/request.json"])
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .env_remove("CHRONO_CI_FIXED_PINS")
            .env_remove("CHRONO_TOOL_CHANNEL")
            .envs(envs.iter().copied())
            .env("PATH", stage.path())
            .env("CHRONO_MISE_FIXTURE", stage.path())
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(status), "{envs:?}: {result:?}");
        let log = fs::read_to_string(&logs)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<(String, Vec<String>)>(line).unwrap())
            .collect::<Vec<_>>();
        (log, result.stderr)
    };
    let record = |name: &str, version: &str| {
        let digest = hex::encode(Sha256::digest(name.as_bytes()));
        format!("{name} = [\"{version}\", \"sha256:{digest}\", \"sha256:{digest}\"]\n")
    };
    fs::write(&legacy, b"previous host selection").unwrap();
    for (fault, status) in [("FIXTURE_BAD_SEED", 1), ("FIXTURE_API_ERROR", 22)] {
        let (calls, _) = run(&[(fault, "1")], status);
        assert!(!receipt.exists());
        assert_eq!(fs::read(&legacy).unwrap(), b"previous host selection");
        if fault == "FIXTURE_BAD_SEED" {
            assert!(calls.iter().all(|(name, _)| name != "chrono-host-release"));
        }
    }
    let (calls, _) = run(&[], 0);
    assert_eq!(calls.iter().filter(|(name, _)| name == "curl").count(), 1);
    assert_eq!(
        calls
            .iter()
            .filter(|(_, args)| args.get(1).is_some_and(|s| s == "--download-pages"))
            .count(),
        1
    );
    let installs: Vec<_> = calls
        .iter()
        .filter(|(n, args)| n == "mise" && args.get(2).is_some_and(|s| s == "install"))
        .map(|(_, args)| &args[3..])
        .collect();
    assert_eq!(
        installs,
        vec![
            vec!["http:fixture@1.2.3", "http:profile@2.1.0-alpha.1"],
            vec![]
        ]
    );
    assert_eq!(
        fs::read_to_string(&receipt).unwrap(),
        record("fixture", "1.2.3") + &record("profile", "2.1.0-alpha.1")
    );
    assert!(!legacy.exists());
    let fixed = stage.path().join("CI fixed.toml");
    fs::write(&fixed, recipe("profile", "8.3.1")).unwrap();
    run(&[("CHRONO_CI_FIXED_PINS", fixed.to_str().unwrap())], 0);
    assert_eq!(
        fs::read_to_string(&receipt).unwrap(),
        record("fixture", "1.2.3") + &record("profile", "8.3.1")
    );
    for (channel, version) in [
        ("stable", "2.0.0"),
        ("preview", "2.1.0-alpha.1"),
        ("v2.4.1-rc.2", "2.4.1-rc.2"),
    ] {
        run(
            &[
                ("CHRONO_CI_FIXED_PINS", fixed.to_str().unwrap()),
                ("CHRONO_TOOL_CHANNEL", channel),
            ],
            0,
        );
        assert_eq!(
            fs::read_to_string(&receipt).unwrap(),
            record("fixture", version) + &record("profile", version)
        );
    }
    let pins = config.join("chrono-harness.toml");
    let exact = |version: &str| {
        let digest = hex::encode(Sha256::digest(b"fixture"));
        let base =
            format!("https://github.com/example/project/releases/download/v{version}/fixture");
        format!(
            "[tools.\"http:fixture\"]\nversion=\"{version}\"\nbin=\"fixture\"\n[tools.\"http:fixture\".platforms]\nlinux-x64={{url=\"{base}-linux-x86_64\",checksum=\"sha256:{digest}\"}}\nmacos-arm64={{url=\"{base}-macos-aarch64\",checksum=\"sha256:{digest}\"}}\n"
        )
    };
    let manifest = exact("1.2.3");
    fs::write(&pins, &manifest).unwrap();
    let ci = [("CHRONO_CI_FIXED_PINS", fixed.to_str().unwrap())];
    let (calls, _) = run(&ci, 0);
    assert!(
        calls
            .iter()
            .all(|(name, _)| name != "curl" && name != "chrono-host-release"),
        "{calls:?}"
    );
    let published = record("fixture", "1.2.3") + &record("profile", "8.3.1");
    assert_eq!(fs::read_to_string(&receipt).unwrap(), published);
    for invalid in [
        exact("1.2.4"),
        manifest.replace("bin=\"fixture\"", "bin=\"other\""),
        manifest.replace("example/project", "example/other"),
        manifest.replace("fixture-linux-x86_64", "other-linux-x86_64"),
        manifest.replace("macos-aarch64", "linux-x86_64"),
        manifest.replacen("sha256:", "sha256:bad", 1),
    ] {
        fs::write(&pins, invalid).unwrap();
        let (calls, _) = run(&[ci[0], ("FIXTURE_API_ERROR", "1")], 22);
        assert!(calls.iter().any(|(name, _)| name == "curl"));
        assert_eq!(fs::read_to_string(&receipt).unwrap(), published);
    }
    fs::write(&pins, &manifest).unwrap();
    run(
        &[
            ci[0],
            ("CHRONO_TOOL_CHANNEL", "v1.2.3"),
            ("FIXTURE_API_ERROR", "1"),
        ],
        22,
    );
    fs::write(stage.path().join("fixture"), b"changed").unwrap();
    let (calls, _) = run(&ci, 1);
    assert!(
        calls
            .iter()
            .all(|(name, _)| name != "curl" && name != "chrono-host-release")
    );
    assert_eq!(fs::read_to_string(&receipt).unwrap(), published);
    fs::write(stage.path().join("fixture"), b"fixture").unwrap();
    fs::remove_file(&pins).unwrap();
    let previous = fs::read(&receipt).unwrap();
    for (channel, status) in [("v9.9.9", 2), ("all", 1), ("", 1), ("v1.2.3\nbad", 1)] {
        let (calls, _) = run(&[("CHRONO_TOOL_CHANNEL", channel)], status);
        if status == 1 {
            assert!(calls.is_empty());
        }
        assert_eq!(fs::read(&receipt).unwrap(), previous);
    }
    run(&[("FIXTURE_DISABLED", r#"["http:fixture"]"#)], 0);
    assert_eq!(
        fs::read_to_string(&receipt).unwrap(),
        record("profile", "2.1.0-alpha.1")
    );
    let (calls, _) = run(
        &[("FIXTURE_DISABLED", r#"["http:fixture","http:profile"]"#)],
        0,
    );
    assert!(calls.iter().all(|(name, _)| name == "mise"));
    assert!(!receipt.exists());
    host_utility_fixtures(stage.path());
    plan["selection"] = json!("host-receipt");
    save(&request, &plan);
    let (pages, _) = run(
        &[
            ("GITHUB_TOKEN", "fixture-token"),
            ("CHRONO_CI_FIXED_PINS", "missing-file"),
        ],
        0,
    );
    assert_eq!(
        pages
            .iter()
            .filter(|(_, args)| args.iter().any(|s| s == "--page-state"))
            .count(),
        2
    );
    assert_eq!(
        pages
            .iter()
            .filter(|(_, args)| args.iter().any(|s| s == "--fresh-mise-tool"))
            .count(),
        2
    );
    assert_eq!(
        fs::read_to_string(&receipt).unwrap(),
        record("fixture", "1.2.3") + &record("profile", "2.1.0-alpha.1")
    );
    let prior = fs::read(&receipt).unwrap();
    // A failed seed has already created both host scratch directories.
    // Keep failed cleanup fixtures inside this test's private parent.
    let parent = stage.path().canonicalize().unwrap();
    for (fault, code, count) in [("", 1, 2), ("work", 25, 1), ("downloads", 26, 2)] {
        let (calls, stderr) = run(
            &[
                ("TMPDIR", parent.to_str().unwrap()),
                ("FIXTURE_BAD_SEED", "1"),
                ("FIXTURE_CLEANUP_FAIL", fault),
            ],
            code,
        );
        let stderr = String::from_utf8(stderr).unwrap();
        assert_eq!(stderr.matches("SHA-256 mismatch").count(), 1, "{stderr}");
        if !fault.is_empty() {
            assert!(stderr.ends_with(&format!("cannot remove {fault}\n")));
        }
        let removed: Vec<_> = calls
            .iter()
            .filter(|(name, args)| name == "rm" && args[0] == "-rf")
            .map(|(_, args)| {
                assert_eq!(args[1], "--");
                Path::new(&args[2])
            })
            .collect();
        assert_eq!(removed.len(), count, "{calls:?}");
        let work = removed[0];
        assert_eq!(
            work.parent(),
            Some(config.canonicalize().unwrap().as_path())
        );
        assert_eq!(work.exists(), fault == "work");
        let seed = Path::new(
            calls
                .iter()
                .find(|(name, _)| name == "curl")
                .unwrap()
                .1
                .last()
                .unwrap(),
        );
        let downloads = seed.parent().unwrap();
        assert_eq!(downloads.parent(), Some(parent.as_path()));
        if count == 2 {
            assert_eq!(removed[1], downloads);
        }
        assert_eq!(downloads.exists(), !fault.is_empty());
        assert!(calls.iter().all(|(name, _)| name != "chrono-host-release"));
        assert_eq!(fs::read(&receipt).unwrap(), prior);
        if work.exists() {
            fs::remove_dir_all(work).unwrap();
        }
        if downloads.exists() {
            fs::remove_dir_all(downloads).unwrap();
        }
    }
    // Scratch cleanup uses rm -rf. Only the selected file and the legacy
    // projection may be touched by the publication commands below.
    let operations = |calls: &[(String, Vec<String>)]| {
        calls
            .iter()
            .filter_map(|(name, args)| {
                if !matches!(name.as_str(), "mv" | "rm") || args.first()?.as_str() != "-f" {
                    return None;
                }
                let file = Path::new(&args[1]).file_name().unwrap().to_str().unwrap();
                Some(format!("{name} {file}"))
            })
            .collect::<Vec<_>>()
    };
    fs::write(&legacy, b"old overlay").unwrap();
    fs::write(&receipt, b"old receipt").unwrap();
    let (calls, stderr) = run(&[("FIXTURE_FAIL_PUBLISH", "1")], 23);
    assert_eq!(stderr, b"receipt publication failed\n");
    assert_eq!(operations(&calls), ["mv versions.toml"]);
    assert_eq!(fs::read(&receipt).unwrap(), b"old receipt");
    assert_eq!(fs::read(&legacy).unwrap(), b"old overlay");
    let (calls, stderr) = run(
        &[("FIXTURE_FAIL_REMOVE", "zz-chrono-harness-resolved.toml")],
        24,
    );
    assert_eq!(stderr, b"selection removal failed\n");
    assert_eq!(
        operations(&calls),
        ["mv versions.toml", "rm zz-chrono-harness-resolved.toml"]
    );
    assert_eq!(fs::read(&receipt).unwrap(), prior);
    assert_eq!(fs::read(&legacy).unwrap(), b"old overlay");
    let disabled = ("FIXTURE_DISABLED", r#"["http:fixture","http:profile"]"#);
    let (calls, stderr) = run(&[disabled, ("FIXTURE_FAIL_REMOVE", "versions.toml")], 24);
    assert_eq!(stderr, b"selection removal failed\n");
    assert_eq!(operations(&calls), ["rm versions.toml"]);
    assert_eq!(fs::read(&receipt).unwrap(), prior);
    assert_eq!(fs::read(&legacy).unwrap(), b"old overlay");
    let (calls, stderr) = run(&[disabled], 0);
    assert!(stderr.is_empty());
    assert_eq!(
        operations(&calls),
        ["rm versions.toml", "rm zz-chrono-harness-resolved.toml"]
    );
    assert!(!receipt.exists());
    assert!(!legacy.exists());
    // An absent executable permits public lookups. A non-executable entry
    // on the same isolated PATH must fail before any release API request.
    let (anonymous, stderr) = run(&[], 0);
    assert!(stderr.is_empty());
    assert!(
        anonymous
            .iter()
            .any(|(_, args)| args.iter().any(|a| a == "--page-state"))
    );
    let gh = stage.path().join("gh");
    fs::write(&gh, []).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o600)).unwrap();
    let (denied, stderr) = run(&[], 1);
    assert_eq!(
        stderr,
        format!("{}\n", std::io::Error::from_raw_os_error(13)).as_bytes()
    );
    assert!(denied.iter().all(|(_, args)| {
        args.iter()
            .all(|a| !a.starts_with("https://api.github.com/") && a != "--page-state")
    }));
    assert_eq!(fs::read(&receipt).unwrap(), prior);
    fs::remove_file(gh).unwrap();
    symlink(model, stage.path().join("gh")).unwrap();
    for selection in ["host-receipt", "receipt"] {
        plan["selection"] = json!(selection);
        save(&request, &plan);
        for (explicit, gh, expected) in [
            ("fixture-token", "cli-token", "fixture-token"),
            ("", "cli-token", "cli-token"),
            ("", "", "logged-in-secret"),
        ] {
            let (calls, stderr) = run(
                &[
                    ("GITHUB_TOKEN", explicit),
                    ("GH_TOKEN", gh),
                    ("FIXTURE_LOGIN", "yes"),
                    ("FIXTURE_EXPECT_TOKEN", expected),
                ],
                0,
            );
            assert_eq!(
                calls.iter().filter(|(name, _)| name == "gh").count(),
                usize::from(explicit.is_empty() && gh.is_empty())
            );
            assert!(stderr.is_empty());
            assert!(!fs::read_to_string(&logs).unwrap().contains(expected));
            assert_eq!(fs::read(&receipt).unwrap(), prior);
        }
        for ending in ["lf", "raw"] {
            let (calls, stderr) = run(
                &[
                    ("FIXTURE_LOGIN", ending),
                    ("FIXTURE_EXPECT_TOKEN", "logged-in-secret"),
                ],
                0,
            );
            assert_eq!(calls.iter().filter(|(name, _)| name == "gh").count(), 1);
            assert!(stderr.is_empty());
            assert!(
                !fs::read_to_string(&logs)
                    .unwrap()
                    .contains("logged-in-secret")
            );
            assert_eq!(fs::read(&receipt).unwrap(), prior);
        }
        for (first, second, login, message) in [
            ("bad value", "valid", "yes", "Invalid GitHub credential"),
            ("", "bad value", "yes", "Invalid GitHub credential"),
            ("", "", "bad", "Invalid GitHub credential"),
            ("", "", "empty", "Invalid GitHub credential"),
            ("", "", "extra", "Invalid GitHub credential"),
            ("", "", "failed", "Unable to query gh login for github.com"),
        ] {
            let (calls, stderr) = run(
                &[
                    ("GITHUB_TOKEN", first),
                    ("GH_TOKEN", second),
                    ("FIXTURE_LOGIN", login),
                ],
                1,
            );
            assert_eq!(stderr, format!("{message}\n").as_bytes());
            assert_eq!(
                calls.iter().filter(|(name, _)| name == "gh").count(),
                usize::from(first.is_empty() && second.is_empty())
            );
            assert!(calls.iter().all(|(_, args)| args.iter().all(
                |arg| arg != "--download-pages" && !arg.starts_with("https://api.github.com/")
            )));
            assert_eq!(fs::read(&receipt).unwrap(), prior);
        }
        let (calls, stderr) = run(&[], 0);
        assert!(stderr.is_empty());
        assert!(calls.iter().any(|(name, _)| name == "gh"));
    }
    plan["selection"] = json!("host-receipt");
    save(&request, &plan);
    for (failure, code, expected) in [
        (
            "fetch",
            22,
            "curl fixture failed\nFailed to read releases for example/project (page 2).\n",
        ),
        ("resolve", 17, "page resolver failed\n"),
        ("invalid", 1, "Unexpected release page state: next \n"),
    ] {
        let (calls, stderr) = run(&[("FIXTURE_SECOND_PAGE", failure)], code);
        assert_eq!(stderr, expected.as_bytes(), "{failure}");
        let mut order = Vec::new();
        for (_, args) in &calls {
            assert!(
                !args
                    .iter()
                    .any(|a| a == "--fresh-mise-tool" || a == "--download-pages")
            );
            if args
                .iter()
                .any(|a| a.starts_with("https://api.github.com/"))
            {
                order.push(if args.last().unwrap().ends_with("&page=1") {
                    "fetch 1"
                } else {
                    "fetch 2"
                });
            }
            if args.iter().any(|a| a == "--page-state") {
                let header = Path::new(args.last().unwrap());
                let page = if header.ends_with("00000000000000000001.headers") {
                    "read 1"
                } else {
                    assert!(header.ends_with("00000000000000000002.headers"));
                    "read 2"
                };
                order.push(page);
            }
        }
        let expected = ["fetch 1", "read 1", "fetch 2", "read 2"];
        assert_eq!(order, &expected[..if failure == "fetch" { 3 } else { 4 }]);
        assert_eq!(fs::read(&receipt).unwrap(), prior);
    }
    for (response, message) in [
        (
            "HTTP/1.1 200 Connection established\r\nX-RateLimit-Remaining: 0\r\n\r\nHTTP/2 403\r\nX-RateLimit-Remaining: 7\r\n",
            "GitHub API access denied.\n",
        ),
        (
            "HTTP/2 403\r\nX-RateLimit-Remaining: 0\r\n",
            "GitHub API rate limit reached.\n",
        ),
        (
            "HTTP/1.1 100 Continue\r\n\r\nHTTP/2 403\r\nx-Ratelimit-remaining:\t0 \r\n",
            "GitHub API rate limit reached.\n",
        ),
        ("HTTP/2 429\r\n", "GitHub API rate limit reached.\n"),
        (
            "HTTP/2 401\r\nX-RateLimit-Remaining: 0\r\n",
            "GitHub API access denied.\n",
        ),
        ("HTTP/2 429\r\n\r\nHTTP/2 502\r\n", ""),
        ("HTTP/2 403\r\n\r\nHTTP/2\r\n", ""),
    ] {
        let (calls, stderr) = run(
            &[
                ("FIXTURE_API_ERROR", "1"),
                ("FIXTURE_RESPONSE", response),
                ("FIXTURE_LOGIN", "yes"),
                ("FIXTURE_EXPECT_TOKEN", "logged-in-secret"),
            ],
            22,
        );
        assert_eq!(
            String::from_utf8(stderr).unwrap(),
            format!(
                "curl fixture failed\n{message}Failed to read releases for example/project (page 1).\n"
            ),
            "{response:?}"
        );
        assert_eq!(
            calls
                .iter()
                .filter(|(_, a)| a.iter().any(|s| s.starts_with("https://api.github.com/")))
                .count(),
            1
        );
        assert_eq!(fs::read(&receipt).unwrap(), prior);
    }
    for (fault, expected, error) in [
        (
            "FIXTURE_API_ERROR",
            22,
            "curl fixture failed\nFailed to read releases for example/project (page 1).\n",
        ),
        (
            "FIXTURE_PAGE_STATE",
            1,
            "Unexpected release page state: invalid\n",
        ),
        ("FIXTURE_CONFIG_ERROR", 13, "config read failed\n"),
    ] {
        let (_, stderr) = run(&[(fault, "invalid"), ("GITHUB_TOKEN", "")], expected);
        assert_eq!(stderr, error.as_bytes());
        assert_eq!(fs::read(&receipt).unwrap(), prior);
    }
    plan["selection"] = json!("receipt");
    plan["ignore_ci_fixed_pins"] = json!(true);
    plan["resolver"]["output"] = json!("mise-tool-with-sed");
    plan["command_lines"] = json!({"refresh_recipe": 196});
    save(&request, &plan);
    let (calls, stderr) = run(&[], 127);
    assert!(
        calls
            .iter()
            .any(|(_, args)| args.iter().any(|a| a == "--mise-tool"))
    );
    assert!(String::from_utf8_lossy(&stderr).contains("sed:"));
    assert_eq!(fs::read(&receipt).unwrap(), prior);
    symlink(model, stage.path().join("sed")).unwrap();
    let (calls, _) = run(
        &[
            ("CHRONO_TOOL_CHANNEL", "v9.9.9"),
            ("FIXTURE_SED_ERROR", "1"),
        ],
        2,
    );
    assert!(calls.iter().all(|(name, _)| name != "sed"));
    assert_eq!(fs::read(&receipt).unwrap(), prior);
    let (calls, stderr) = run(&[("FIXTURE_BAD_SEED", "1"), ("FIXTURE_LOGIN", "bad")], 1);
    assert!(String::from_utf8_lossy(&stderr).contains("SHA-256 mismatch"));
    assert!(
        calls
            .iter()
            .all(|(name, _)| name != "gh" && name != "chrono-host-release")
    );
    assert_eq!(fs::read(&receipt).unwrap(), prior);
    let (calls, stderr) = run(&[("FIXTURE_SED_ERROR", "1")], 23);
    assert_eq!(stderr, b"sed fixture failed\n");
    assert!(calls.iter().any(|(name, _)| name == "sed"));
    assert_eq!(fs::read(&receipt).unwrap(), prior);
    let (calls, _) = run(&[("CHRONO_CI_FIXED_PINS", "absent unused pin")], 0);
    assert_eq!(calls.iter().filter(|(name, _)| name == "sed").count(), 2);
    assert_eq!(fs::read(&receipt).unwrap(), prior);
    plan["resolver"].as_object_mut().unwrap().remove("output");
    plan["selection"] = json!("mise-overlay");
    save(&request, &plan);
    run(&[("CHRONO_TOOL_CHANNEL", "stable")], 0);
    let projected = recipe("fixture", "2.0.0") + &recipe("profile", "2.0.0");
    assert_eq!(fs::read_to_string(&legacy).unwrap(), projected);
    run(&[("CHRONO_FAIL_MISE", "1")], 9);
    assert_eq!(fs::read_to_string(&legacy).unwrap(), projected);
    run(
        &[("FIXTURE_DISABLED", r#"["http:fixture","http:profile"]"#)],
        0,
    );
    assert!(!legacy.exists());
}

#[cfg(test)]
#[test]
fn mise_registry_rejects_invalid_config_selectors_before_starting_the_installer() {
    let stage = tempdir().unwrap();
    let root = stage.path().canonicalize().unwrap().join("host");
    let harness = root.join(".chrono-harness");
    let selection = harness.join("state/tool-selection");
    fs::create_dir_all(&selection).unwrap();
    fs::create_dir_all(root.join(".config/mise/conf.d")).unwrap();
    let receipt = selection.join("versions.toml");
    fs::write(&receipt, b"previous receipt").unwrap();
    let model = env!("CARGO_BIN_EXE_distribution-transport-fixture");
    symlink(model, stage.path().join("mise")).unwrap();
    let platform = if cfg!(target_os = "macos") {
        "macos-aarch64"
    } else {
        "linux-x86_64"
    };
    save(
        &harness.join("request.json"),
        &json!({"selection":"receipt","bind_registered":true,
        "tools":[{"command":"fixture","repository":"example/project","selector":"pinned"}],
        "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}}),
    );
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"))
            .args(["install-mise", "--host-root"])
            .arg(&root)
            .args(["--request", ".chrono-harness/request.json"])
            .env_remove("CHRONO_TOOL_CHANNEL")
            .env("PATH", stage.path())
            .env("CHRONO_MISE_FIXTURE", stage.path())
            .output()
            .unwrap()
    };
    let registry = harness.join("config.json");
    symlink(stage.path(), harness.join("linked")).unwrap();
    for (selected, status) in [
        (Value::Null, 5),
        (json!("../outside.json"), 1),
        (json!("/outside.json"), 1),
        (json!(".chrono-harness/absent.json"), 1),
        (json!(".chrono-harness/linked/foreign.json"), 1),
    ] {
        save(
            &registry,
            &json!({"schema":"chrono-git-configs/v1","platforms":{(platform):selected}}),
        );
        let output = run();
        assert_eq!(output.status.code(), Some(status), "{selected}: {output:?}");
        if selected == json!(".chrono-harness/linked/foreign.json") {
            assert_eq!(
                output.stderr,
                b"Symbolic link in host config path: .chrono-harness/linked\n"
            );
        }
        assert!(!stage.path().join("calls").exists());
        assert_eq!(fs::read(&receipt).unwrap(), b"previous receipt");
    }
    for (tools, reason) in [
        (Value::Null, "Cannot iterate over null (null)"),
        (json!(false), "Cannot iterate over boolean (false)"),
        (json!(7), "Cannot iterate over number (7)"),
        (json!("bad"), "Cannot iterate over string (\"bad\")"),
        (json!([]), ""),
        (json!([{"program":"mise"}]), ""),
        (json!({"system":{"program":"mise"}}), ""),
        (
            json!([{"program":".chrono-harness/bin"},{"program":".chrono-harness/bins/other"}]),
            "",
        ),
        (json!([null, false]), "startswith() requires string inputs"),
        (json!([{}, 9]), "startswith() requires string inputs"),
        (
            json!([true, null]),
            "Cannot index boolean with string \"program\"",
        ),
        (
            json!([9, "later"]),
            "Cannot index number with string \"program\"",
        ),
        (
            json!([[], {}]),
            "Cannot index array with string \"program\"",
        ),
        (
            json!([{"program":".chrono-harness/bin/tool"},{"program":null}]),
            "startswith() requires string inputs",
        ),
        (
            json!([{"program":3}]),
            "startswith() requires string inputs",
        ),
        (
            json!(["invalid"]),
            "Cannot index string with string \"program\"",
        ),
    ] {
        save(&registry, &json!({"tools":tools}));
        let output = run();
        let expected_status = if reason.is_empty() { 4 } else { 5 };
        let lines = fs::read_to_string(&registry).unwrap().lines().count();
        let stderr = if reason.is_empty() {
            String::new()
        } else {
            format!("jq: error (at ./.chrono-harness/config.json:{lines}): {reason}\n")
        };
        assert_eq!(
            output.status.code(),
            Some(expected_status),
            "{tools}: {output:?}"
        );
        assert!(output.stdout.is_empty());
        assert_eq!(output.stderr, stderr.as_bytes());
        assert!(!stage.path().join("calls").exists());
        assert_eq!(fs::read(&receipt).unwrap(), b"previous receipt");
    }
    // Object order is the input order, including when the second key sorts first.
    fs::write(&registry, r#"{"tools":{"z":{"program":3},"a":"wrong"}}"#).unwrap();
    let output = run();
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(
        output.stderr,
        b"jq: error (at ./.chrono-harness/config.json:1): startswith() requires string inputs\n"
    );
    assert!(!stage.path().join("calls").exists());
    assert_eq!(fs::read(&receipt).unwrap(), b"previous receipt");
}

#[cfg(not(verus_keep_ghost))]
#[test]
fn action_install_checks_companions_in_recipe_order_before_exposing_the_executable() {
    let stage = tempdir().unwrap();
    let curl = stage.path().join("curl");
    symlink(env!("CARGO_BIN_EXE_distribution-transport-fixture"), &curl).unwrap();
    let log = stage.path().join("curl.log");
    let pin = stage.path().join("mise.toml");
    let outputs = stage.path().join("outputs");
    let paths = stage.path().join("paths");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    cmd.args(["install-component-action", "z-main"])
        .arg(&pin)
        .env("RUNNER_OS", "Linux")
        .env("RUNNER_ARCH", "ARM64")
        .env("RUNNER_TEMP", stage.path())
        .env("ADD_TO_PATH", "true")
        .env("GITHUB_PATH", &paths)
        .env("GITHUB_OUTPUT", &outputs)
        .env("PATH", stage.path())
        .env("CHRONO_ACTION_CURL_LOG", &log);
    let rows=[("z-main","linux-arm64"),("a-helper","linux-arm64")].map(|(name,platform)| {
        let digest=hex::encode(Sha256::digest(name.as_bytes()));
        format!("[tools.\"http:{name}\"]\nbin=\"{name}\"\n[tools.\"http:{name}\".platforms]\n{platform}={{url=\"https://example.invalid/{name}\",checksum=\"sha256:{digest}\"}}\n")
    });
    fs::write(
        &pin,
        rows[0].clone() + &rows[1].replace("linux-arm64", "macos-arm64"),
    )
    .unwrap();
    let missing = cmd.output().unwrap();
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        String::from_utf8(missing.stderr)
            .unwrap()
            .contains("a-helper has no fixed release asset for linux-arm64")
    );
    assert!(!log.exists() && !paths.exists() && !outputs.exists());
    let valid = rows.concat();
    for invalid in [
        "tools = 42".to_owned(),
        valid.replace("bin=\"a-helper\"", "bin=42"),
        valid.replace("bin=\"a-helper\"", "bin=\"..\""),
    ] {
        fs::write(&pin, &invalid).unwrap();
        let result = cmd.output().unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(!result.stderr.is_empty());
        assert!(!log.exists() && !paths.exists() && !outputs.exists());
    }
    fs::write(&pin, &valid).unwrap();
    cmd.env_remove("RUNNER_OS");
    let absent = cmd.output().unwrap();
    assert_eq!(absent.status.code(), Some(1));
    assert_eq!(absent.stderr, b"missing RUNNER_OS\n");
    use std::os::unix::ffi::OsStrExt;
    cmd.env("RUNNER_OS", std::ffi::OsStr::from_bytes(b"\xff"));
    let malformed = cmd.output().unwrap();
    assert_eq!(malformed.status.code(), Some(1));
    assert_eq!(malformed.stderr, absent.stderr);
    assert!(!log.exists() && !paths.exists() && !outputs.exists());
    cmd.env("RUNNER_OS", "Windows");
    let unsupported = cmd.output().unwrap();
    assert_eq!(unsupported.status.code(), Some(2));
    assert!(!log.exists());
    cmd.env("RUNNER_OS", "Linux")
        .env("CHRONO_ACTION_CURL_FAILURE", "22");
    assert_eq!(cmd.output().unwrap().status.code(), Some(22));
    assert!(!paths.exists() && !outputs.exists());
    cmd.env_remove("CHRONO_ACTION_CURL_FAILURE");
    fs::write(&log, "").unwrap();
    fs::write(
        &pin,
        valid.replace(&hex::encode(Sha256::digest(b"a-helper")), &"0".repeat(64)),
    )
    .unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert_eq!(fs::read_to_string(&log).unwrap(), "z-main\na-helper\n");
    assert!(!paths.exists() && !outputs.exists());
    fs::write(&pin, &rows[1]).unwrap();
    fs::write(&log, "").unwrap();
    let missing_program = cmd.output().unwrap();
    assert_eq!(missing_program.status.code(), Some(1));
    assert!(missing_program.stdout.is_empty() && missing_program.stderr.is_empty());
    assert_eq!(fs::read_to_string(&log).unwrap(), "a-helper\n");
    assert!(!paths.exists() && !outputs.exists());

    fs::write(&pin, &valid).unwrap();
    fs::write(&outputs, "previous=yes\n").unwrap();
    cmd.env("GITHUB_PATH", stage.path());
    let path_failure = cmd.output().unwrap();
    assert_eq!(path_failure.status.code(), Some(1));
    assert_eq!(fs::read_to_string(&outputs).unwrap(), "previous=yes\n");

    cmd.env("GITHUB_PATH", &paths)
        .env("GITHUB_OUTPUT", stage.path());
    let output_failure = cmd.output().unwrap();
    assert_eq!(output_failure.status.code(), Some(1));
    let exposed = fs::read_to_string(&paths).unwrap();
    let exposed = Path::new(exposed.trim_end());
    assert_eq!(fs::read(exposed.join("z-main")).unwrap(), b"z-main");
    assert_eq!(fs::read(exposed.join("a-helper")).unwrap(), b"a-helper");
    assert_eq!(fs::read_to_string(&outputs).unwrap(), "previous=yes\n");

    fs::remove_file(&paths).unwrap();
    cmd.env("GITHUB_OUTPUT", &outputs);
    fs::write(&outputs, "existing=yes\n").unwrap();
    let result = cmd.output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(result.stdout.is_empty());
    let dir = fs::read_to_string(&paths).unwrap();
    let dir = Path::new(dir.trim_end());
    assert_eq!(fs::read(dir.join("z-main")).unwrap(), b"z-main");
    assert_eq!(fs::read(dir.join("a-helper")).unwrap(), b"a-helper");
    assert_eq!(
        fs::metadata(dir.join("a-helper"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
    assert_eq!(
        fs::read_to_string(outputs).unwrap(),
        format!(
            "existing=yes\nexecutable={}/z-main\npin={}\n",
            dir.display(),
            pin.display()
        )
    );
}

#[test]
fn historical_action_replays_only_registered_pins_and_publishes_complete_bindings() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    symlink(
        env!("CARGO_BIN_EXE_distribution-transport-fixture"),
        root.join("curl"),
    )
    .unwrap();
    let action = root.join("action.yml");
    let bindings = root.join("bindings.json");
    let environment = root.join("github.env");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    cmd.env_clear()
        .env("PATH", &root)
        .env("COMPONENT_REPLAY_FIXTURE", &root)
        .env("RUNNER_OS", "Linux")
        .env("RUNNER_ARCH", "X64")
        .env("RUNNER_TEMP", &root)
        .env("GITHUB_ENV", &environment)
        .arg("install-fixed-components")
        .arg("--action")
        .arg(&action)
        .arg("--bindings")
        .arg(&bindings);
    let lock = root.join("actions.lock");
    assert!(cmd.output().unwrap().status.success());
    assert!(!environment.exists());
    let registered = json!({"components":[
        {"repository":"chrono-harness/first","program":"first","owner_id":101,"repo_id":201,"environment":"CHRONO_CI_FIRST_EXECUTABLE"},
        {"repository":"chrono-harness/second","program":"second","owner_id":101,"repo_id":202,"environment":"CHRONO_CI_SECOND_EXECUTABLE"}
    ]});
    fs::write(&bindings, serde_json::to_vec(&registered).unwrap()).unwrap();
    let selection = r#"runs:
  using: composite
  steps:
    - id: one
      uses: chrono-harness/first@1111111111111111111111111111111111111111
    - id: two
      uses: chrono-harness/second@2222222222222222222222222222222222222222
    - shell: bash
      env:
        CHRONO_CI_FIRST_EXECUTABLE: ${{ steps.one.outputs.executable }}
        CHRONO_CI_SECOND_EXECUTABLE: ${{ steps.two.outputs.executable }}
      run: |
        printf 'CHRONO_CI_FIRST_EXECUTABLE=%s\n' "$CHRONO_CI_FIRST_EXECUTABLE" >> "$GITHUB_ENV"
        printf 'CHRONO_CI_SECOND_EXECUTABLE=%s\n' "$CHRONO_CI_SECOND_EXECUTABLE" >> "$GITHUB_ENV"
"#;
    fs::write(&environment, "previous=value\n").unwrap();
    let rejected_before_fetch = |result: std::process::Output, expected: &str| {
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(result.stdout.is_empty());
        assert_eq!(result.stderr, format!("{expected}\n").as_bytes());
        assert!(!root.join("calls").exists());
        assert_eq!(
            fs::read_to_string(&environment).unwrap(),
            "previous=value\n"
        );
    };
    // No lock argument here. A missing lock must not mask invalid input.
    let (header, rest) = selection.split_at(selection.find("    - id: one").unwrap());
    let (one, rest) = rest.split_at(rest.find("    - id: two").unwrap());
    let (two, publish) = rest.split_at(rest.find("    - shell:").unwrap());
    let (mapping, commands) = publish.split_at(publish.find("        printf").unwrap());
    let (line_a, line_b) = commands.split_once('\n').unwrap();
    let invalid_publication = "unsupported historical environment publication";
    for (other, reason) in [
        (
            format!("{header}{publish}{one}{two}"),
            "expected fixed components followed by their environment mapping",
        ),
        (
            format!("{header}{one}{publish}{publish}"),
            "unexpected component step",
        ),
        (
            format!("{header}{one}{two}{mapping}{line_a}\n{line_a}\n"),
            invalid_publication,
        ),
        (format!("{selection}{line_a}\n"), invalid_publication),
        (
            format!("{header}{one}{two}{mapping}{line_b}"),
            invalid_publication,
        ),
        (
            selection.replace("chrono-harness/first@", "unknown/first@"),
            "unregistered component unknown/first",
        ),
        (
            selection.replace(&"1".repeat(40), "main"),
            "invalid or duplicate fixed component selection",
        ),
        (
            selection.replace("id: two", "id: one"),
            "invalid or duplicate fixed component selection",
        ),
        (
            selection.replace("steps.two.outputs", "steps.one.outputs"),
            "unexpected historical binding for CHRONO_CI_SECOND_EXECUTABLE",
        ),
        (
            selection.replace("printf 'CHRONO_CI_FIRST", "unexpected 'CHRONO_CI_FIRST"),
            "unsupported historical environment publication",
        ),
    ] {
        fs::write(&action, other).unwrap();
        rejected_before_fetch(cmd.output().unwrap(), reason);
    }
    fs::write(&action, selection).unwrap();
    for (repository, variable, reason) in [
        (
            "external/second",
            "CHRONO_CI_SECOND_EXECUTABLE",
            "unexpected component repository external/second",
        ),
        (
            "chrono-harness/first",
            "CHRONO_CI_SECOND_EXECUTABLE",
            "duplicate component repository",
        ),
        (
            "chrono-harness/second",
            "CHRONO_CI_FIRST_EXECUTABLE",
            "invalid or duplicate component registration",
        ),
        (
            "chrono-harness/first",
            "CHRONO_CI_FIRST_EXECUTABLE",
            "invalid or duplicate component registration",
        ),
        (
            "external/first",
            "CHRONO_CI_FIRST_EXECUTABLE",
            "unexpected component repository external/first",
        ),
    ] {
        let mut other = registered.clone();
        other["components"][1]["repository"] = json!(repository);
        other["components"][1]["environment"] = json!(variable);
        fs::write(&bindings, serde_json::to_vec(&other).unwrap()).unwrap();
        rejected_before_fetch(cmd.output().unwrap(), reason);
    }
    fs::write(&bindings, serde_json::to_vec(&registered).unwrap()).unwrap();
    let recipe = |repo: &str, tools: &[&str]| {
        tools.iter().map(|tool|{
            let digest=hex::encode(Sha256::digest(tool.as_bytes()));
            format!("[tools.\"http:{tool}\"]\nbin=\"{tool}\"\n[tools.\"http:{tool}\".platforms]\nlinux-x64={{url=\"https://github.com/chrono-harness/{repo}/releases/download/v1/{tool}\",checksum=\"sha256:{digest}\"}}\n")
        }).collect::<String>()
    };
    let first_recipe = recipe("first", &["first", "helper"]);
    let second_recipe = recipe("second", &["second"]);
    fs::write(root.join("first"), &first_recipe).unwrap();
    fs::write(root.join("second"), &second_recipe).unwrap();
    // Selection order differs from registry order and from the permitted printf order.
    fs::write(&action, format!("{header}{two}{one}{publish}")).unwrap();
    let done = cmd.output().unwrap();
    assert!(
        done.status.success() && done.stderr.is_empty() && done.stdout.is_empty(),
        "{done:?}"
    );
    let calls = fs::read_to_string(root.join("calls")).unwrap();
    let urls: Vec<_> = calls.lines().collect();
    assert_eq!(urls.len(), 5);
    assert!(urls[0].contains("/second/") && urls[1].contains("/second?request="));
    assert!(urls[2].contains("/first/") && urls[3].contains("/first?request="));
    assert!(urls[4].contains("/helper?request="));
    let saved: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .as_encoded_bytes()
                .starts_with(b"chrono-component-pins.")
        })
        .collect();
    assert_eq!(saved.len(), 1);
    assert_eq!(fs::read_dir(&saved[0]).unwrap().count(), 2);
    for (name, digit, bytes) in [
        ("first", "1", &first_recipe),
        ("second", "2", &second_recipe),
    ] {
        let path = saved[0].join(format!("{name}-{}.toml", digit.repeat(40)));
        assert_eq!(fs::read(path).unwrap(), bytes.as_bytes());
    }
    let values = fs::read_to_string(&environment).unwrap();
    let rows: Vec<_> = values.lines().collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], "previous=value");
    for (line, key, name) in [(rows[1], "SECOND", "second"), (rows[2], "FIRST", "first")] {
        let path = Path::new(
            line.strip_prefix(&format!("CHRONO_CI_{key}_EXECUTABLE="))
                .unwrap(),
        );
        assert_eq!(path.file_name().unwrap(), name);
        assert_eq!(fs::read(path).unwrap(), name.as_bytes());
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
    fs::write(&environment, "previous=value\n").unwrap();
    fs::write(&action, selection).unwrap();
    fs::remove_file(root.join("calls")).unwrap();
    let check_final_failure = |result: std::process::Output, code: i32, message: &[u8]| {
        assert_eq!(result.status.code(), Some(code), "{result:?}");
        assert!(result.stdout.is_empty());
        assert_eq!(result.stderr, message);
        let calls = fs::read_to_string(root.join("calls")).unwrap();
        assert_eq!(calls.lines().count(), 5);
        assert!(calls.lines().last().unwrap().contains("/second?request="));
        assert_eq!(fs::read(&environment).unwrap(), b"previous=value\n");
        fs::remove_file(root.join("calls")).unwrap();
    };
    check_final_failure(
        cmd.env("FIXTURE_LAST_ASSET_FAIL", "1").output().unwrap(),
        37,
        b"",
    );
    cmd.env_remove("FIXTURE_LAST_ASSET_FAIL");
    let hash = hex::encode(Sha256::digest(b"second"));
    fs::write(
        root.join("second"),
        second_recipe.replace(&hash, &"0".repeat(64)),
    )
    .unwrap();
    check_final_failure(cmd.output().unwrap(), 1, b"");
    fs::write(root.join("second"), &second_recipe).unwrap();
    let mut missing = registered.clone();
    missing["components"][1]["program"] = json!("absent");
    save(&bindings, &missing);
    check_final_failure(cmd.output().unwrap(), 1, b"missing executable absent\n");
    save(&bindings, &registered);
    cmd.arg("--actions-lock")
        .arg(&lock)
        .args(["--workflow", ".github/workflows/check.yml"]);
    fs::remove_file(&action).unwrap();
    assert!(cmd.output().unwrap().status.success());
    assert!(!root.join("calls").exists());
    assert_eq!(fs::read(&environment).unwrap(), b"previous=value\n");
    fs::create_dir(&action).unwrap();
    rejected_before_fetch(
        cmd.output().unwrap(),
        "expected a regular fixed component action file",
    );
    fs::remove_dir(&action).unwrap();
    fs::write(&action, selection).unwrap();
    let first = format!("chrono-harness/first@{}", "1".repeat(40));
    let second = format!("chrono-harness/second@{}", "2".repeat(40));
    let locked = json!({"version":"v0.0.3","workflows":{".github/workflows/check.yml":[first,second]},
        "dependencies":{&first:{"commit":format!("sha1-{}","1".repeat(40)),"owner_id":101,"repo_id":201},
                        &second:{"commit":format!("sha1-{}","2".repeat(40)),"owner_id":101,"repo_id":202}}});
    let first_error = "component pin disagrees with the GitHub Actions lock: chrono-harness/first";
    let second_error =
        "component pin disagrees with the GitHub Actions lock: chrono-harness/second";
    let version_error = "unsupported GitHub Actions lock version";
    let workflow = ".github/workflows/check.yml";
    let mut check_lock = |other: &Value, reason: &str| {
        fs::write(&lock, serde_json::to_vec(other).unwrap()).unwrap();
        rejected_before_fetch(cmd.output().unwrap(), reason);
    };
    let mut missing = locked.clone();
    missing["version"] = json!("unknown");
    check_lock(&missing, version_error);
    missing["workflows"] = json!({});
    check_lock(&missing, version_error);
    missing["version"] = json!("v0.0.3");
    check_lock(&missing, "missing workflow in GitHub Actions lock");
    for (uses, reason) in [
        (json!([first]), second_error),
        (json!([first, first, second]), first_error),
        (json!([second, first, null, second]), second_error),
    ] {
        let mut wrong = locked.clone();
        wrong["workflows"][workflow] = uses;
        check_lock(&wrong, reason);
    }
    for (field, value) in [
        ("commit", json!(format!("sha1-{}", "2".repeat(40)))),
        ("owner_id", json!(102)),
        ("repo_id", json!(202)),
    ] {
        let mut wrong = locked.clone();
        wrong["dependencies"][&first][field] = value;
        check_lock(&wrong, first_error);
    }
    for host in [json!("example.org"), json!(null), json!(7)] {
        let mut wrong = locked.clone();
        wrong["dependencies"][&second]["hostname"] = host;
        check_lock(&wrong, second_error);
        wrong["dependencies"][&first]["owner_id"] = json!(0);
        check_lock(&wrong, first_error);
    }
    let mut valid = locked.clone();
    valid["dependencies"][&second]["hostname"] = json!("github.com");
    valid["workflows"][".github/workflows/check.yml"] = json!([null, second, first, "other"]);
    fs::write(&lock, serde_json::to_vec(&valid).unwrap()).unwrap();
    let first = first_recipe;
    let second = second_recipe;
    for invalid in [
        first.replace("bin=\"helper\"", "bin=\"first\""),
        first.replace("/v1/helper", "/v1/.."),
        first.replacen("sha256:", "md5:", 1),
    ] {
        fs::write(root.join("first"), invalid).unwrap();
        let result = cmd.output().unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert_eq!(
            result.stderr,
            b"invalid or duplicate registered component asset\n"
        );
        let calls = fs::read_to_string(root.join("calls")).unwrap();
        assert_eq!(
            calls,
            format!(
                "https://raw.githubusercontent.com/chrono-harness/first/{}/mise.toml\n",
                "1".repeat(40)
            )
        );
        assert_eq!(
            fs::read_to_string(&environment).unwrap(),
            "previous=value\n"
        );
        fs::remove_file(root.join("calls")).unwrap();
    }
    fs::write(root.join("first"), &first).unwrap();
    fs::write(root.join("second"), &second).unwrap();
    fs::write(root.join("fail-fetch"), "").unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(22));
    assert_eq!(
        fs::read_to_string(&environment).unwrap(),
        "previous=value\n"
    );
    let calls = fs::read_to_string(root.join("calls")).unwrap();
    assert_eq!(calls.lines().count(), 4);
    assert!(calls.lines().nth(2).unwrap().contains("/helper?request="));
    assert!(calls.ends_with(&format!("/second/{}/mise.toml\n", "2".repeat(40))));
    fs::remove_file(root.join("fail-fetch")).unwrap();
    fs::write(
        root.join("second"),
        second.replace("chrono-harness/second/", "other/second/"),
    )
    .unwrap();
    let rejected = cmd.output().unwrap();
    assert_eq!(rejected.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("outside its registered release"));
    assert_eq!(
        fs::read_to_string(&environment).unwrap(),
        "previous=value\n"
    );
    fs::write(root.join("second"), second).unwrap();
    let done = cmd.output().unwrap();
    assert!(done.status.success(), "{done:?}");
    assert!(done.stdout.is_empty());
    let values = fs::read_to_string(&environment).unwrap();
    let rows: Vec<_> = values.lines().collect();
    assert_eq!(rows[0], "previous=value");
    assert_eq!(rows.len(), 3);
    for (line, name, key) in [
        (rows[1], "first", "CHRONO_CI_FIRST_EXECUTABLE"),
        (rows[2], "second", "CHRONO_CI_SECOND_EXECUTABLE"),
    ] {
        let (variable, path) = line.split_once('=').unwrap();
        assert_eq!(variable, key);
        let path = Path::new(path);
        assert_eq!(path.file_name().unwrap(), name);
        assert!(
            path.parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("chrono-component.")
        );
        assert_eq!(fs::read_to_string(path).unwrap(), name);
        if name == "first" {
            assert_eq!(
                fs::read_to_string(path.with_file_name("helper")).unwrap(),
                "helper"
            );
        }
    }
}

#[cfg(test)]
#[test]
fn host_receipt_preserves_install_errors_and_reads_its_single_registry_after_publication() {
    let stage = tempdir().unwrap();
    let root = stage.path().join("host");
    let harness = root.join(".chrono-harness");
    let config = root.join(".config/mise/conf.d");
    let selection = harness.join("state/tool-selection");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&selection).unwrap();
    let receipt = selection.join("versions.toml");
    fs::write(&receipt, b"previous receipt").unwrap();
    let binary = stage.path().join("fixture");
    fs::write(&binary, b"verified").unwrap();
    let hash = hex::encode(Sha256::digest(b"verified"));
    fs::write(config.join("chrono-harness.toml"), format!("[tools.\"http:fixture\"]\nversion=\"1.2.3\"\n[tools.\"http:fixture\".platforms]\nlinux-x64={{checksum=\"sha256:{hash}\"}}\nmacos-arm64={{checksum=\"sha256:{hash}\"}}\n")).unwrap();
    save(
        &harness.join("request.json"),
        &json!({"selection":"host-receipt","mise_settings_line":103,"registry_line":263,"command_lines":{"platform":86,"work":93,"channel":11,"download_seed":161,"digest_shasum":89,"verified_path":70},"bind_registered":true,
        "tools":[{"command":"fixture","repository":"example/project","selector":"pinned"}],
        "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}}),
    );
    let registry = harness.join("config.json");
    fs::write(
        &registry,
        "{\n  \"schema\": \"chrono-git-configs/v1\",\n  \"tools\": null\n}\n",
    )
    .unwrap();
    symlink(
        env!("CARGO_BIN_EXE_distribution-transport-fixture"),
        stage.path().join("mise"),
    )
    .unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    cmd.args(["install-mise", "--host-root"])
        .arg(&root)
        .args(["--request", ".chrono-harness/request.json"])
        .env("PATH", stage.path())
        .env("CHRONO_MISE_FIXTURE", stage.path())
        .env_remove("CHRONO_TOOL_CHANNEL")
        .env("CHRONO_CI_FIXED_PINS", stage.path().join("absent"));
    let empty = stage.path().join("empty path");
    fs::create_dir(&empty).unwrap();
    cmd.env("PATH", &empty)
        .env("CHRONO_PUBLIC_SH_ENTRY", "custom/install.sh");
    let unsupported = cmd.output().unwrap();
    assert_eq!(unsupported.status.code(), Some(1));
    let uname = if cfg!(target_os = "macos") {
        "custom/install.sh: line 86: uname: command not found\n"
    } else {
        "custom/install.sh: 86: uname: not found\n"
    };
    assert_eq!(
        unsupported.stderr,
        format!("{uname}{uname}Unsupported installation platform.\n").as_bytes()
    );
    assert_eq!(fs::read(&receipt).unwrap(), b"previous receipt");
    let fixture = env!("CARGO_BIN_EXE_distribution-transport-fixture");
    symlink(fixture, empty.join("uname")).unwrap();
    let missing_temp = cmd.output().unwrap();
    assert_eq!(missing_temp.status.code(), Some(127));
    let mktemp = if cfg!(target_os = "macos") {
        "custom/install.sh: line 93: mktemp: command not found\n"
    } else {
        "custom/install.sh: 93: mktemp: not found\n"
    };
    assert_eq!(missing_temp.stderr, mktemp.as_bytes());
    fs::remove_file(empty.join("uname")).unwrap();
    host_utility_fixtures(&empty);
    host_utility_fixtures(stage.path());
    let temp_error = cmd.env("FIXTURE_MKTEMP_ERROR", "1").output().unwrap();
    assert_eq!(temp_error.status.code(), Some(12));
    assert_eq!(temp_error.stderr, b"mktemp fixture failure\n");
    cmd.env_remove("FIXTURE_MKTEMP_ERROR");
    let unknown = cmd.env("FIXTURE_UNAME_M", "other").output().unwrap();
    assert_eq!(unknown.status.code(), Some(1));
    assert_eq!(unknown.stderr, b"Unsupported installation platform.\n");
    cmd.env_remove("FIXTURE_UNAME_M");
    let absent = cmd.output().unwrap();
    assert_eq!(absent.status.code(), Some(127));
    assert!(absent.stdout.is_empty());
    let expected = if cfg!(target_os = "macos") {
        "custom/install.sh: line 103: mise: command not found\n"
    } else {
        "custom/install.sh: 103: mise: not found\n"
    };
    assert_eq!(absent.stderr, expected.as_bytes());
    // A line or script name alone cannot identify a source location.
    let plain = if cfg!(target_os = "macos") {
        "mise: command not found\n"
    } else {
        "mise: not found\n"
    };
    let no_entry = cmd.env_remove("CHRONO_PUBLIC_SH_ENTRY").output().unwrap();
    assert_eq!(no_entry.status.code(), Some(127));
    assert_eq!(no_entry.stderr, plain.as_bytes());
    cmd.env("CHRONO_PUBLIC_SH_ENTRY", "custom/install.sh");
    let request = harness.join("request.json");
    let previous = fs::read(&request).unwrap();
    let mut plan: Value = serde_json::from_slice(&previous).unwrap();
    plan.as_object_mut().unwrap().remove("mise_settings_line");
    save(&request, &plan);
    let no_line = cmd.output().unwrap();
    assert_eq!(no_line.status.code(), Some(127));
    assert_eq!(no_line.stderr, plain.as_bytes());
    fs::write(&request, previous).unwrap();

    // PATH lookup can skip a cyclic link or report the loop directly.
    // Observe the same isolated launch independently of the installer.
    symlink("mise", empty.join("mise")).unwrap();
    let launch = Command::new("mise")
        .args(["settings", "get", "disable_tools"])
        .env("PATH", &empty)
        .current_dir(&root)
        .output()
        .unwrap_err();
    let cycle = cmd.output().unwrap();
    assert!(cycle.stdout.is_empty());
    match launch.raw_os_error() {
        Some(libc::ENOENT) => {
            assert_eq!(cycle.status.code(), Some(127));
            assert_eq!(cycle.stderr, expected.as_bytes());
        }
        Some(libc::ELOOP) => {
            assert_eq!(cycle.status.code(), Some(1));
            assert_eq!(cycle.stderr, format!("{launch}\n").as_bytes());
        }
        _ => panic!("unexpected cyclic lookup failure: {launch}"),
    }
    assert_eq!(fs::read(&receipt).unwrap(), b"previous receipt");
    fs::remove_file(empty.join("mise")).unwrap();
    fs::write(empty.join("mise"), b"not executable").unwrap();
    let denied = cmd.output().unwrap();
    let (code, message) = if cfg!(target_os = "macos") {
        (
            1,
            format!(
                "custom/install.sh: line 103: {}: Permission denied\n",
                empty.join("mise").display()
            ),
        )
    } else {
        (
            127,
            "custom/install.sh: 103: mise: Permission denied\n".to_owned(),
        )
    };
    assert_eq!(denied.status.code(), Some(code));
    assert_eq!(denied.stderr, message.as_bytes());
    let channel = cmd.env("CHRONO_TOOL_CHANNEL", "").output().unwrap();
    assert_eq!(channel.status.code(), Some(1));
    assert_eq!(channel.stderr, b"Invalid CHRONO_TOOL_CHANNEL.\n");
    cmd.env_remove("CHRONO_TOOL_CHANNEL")
        .env("PATH", stage.path());
    for signal in ["HUP", "INT", "TERM"] {
        let interrupted = cmd
            .env("FIXTURE_INTERRUPT_INSTALL", signal)
            .output()
            .unwrap();
        assert_eq!(
            interrupted.status.code(),
            Some(1),
            "{signal}: {interrupted:?}"
        );
        assert!(interrupted.stdout.is_empty() && interrupted.stderr.is_empty());
        assert_eq!(fs::read(&receipt).unwrap(), b"previous receipt");
        assert!(fs::read_dir(&config).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .as_encoded_bytes()
                .starts_with(b".chrono-install.")
        }));
    }
    cmd.env_remove("FIXTURE_INTERRUPT_INSTALL");
    let missing_command = |name: &str, line| {
        if cfg!(target_os = "macos") {
            format!("custom/install.sh: line {line}: {name}: command not found\n")
        } else {
            format!("custom/install.sh: {line}: {name}: not found\n")
        }
    };
    let exact = cmd.env("CHRONO_TOOL_CHANNEL", "v1.2.3").output().unwrap();
    assert_eq!(exact.status.code(), Some(1));
    assert_eq!(
        exact.stderr,
        (missing_command("grep", 11)
            + "CHRONO_TOOL_CHANNEL expects stable, preview or an exact v tag.\n")
            .as_bytes()
    );
    let no_curl = cmd.env("CHRONO_TOOL_CHANNEL", "stable").output().unwrap();
    assert_eq!(no_curl.status.code(), Some(127));
    assert_eq!(no_curl.stderr, missing_command("curl", 161).as_bytes());
    cmd.env_remove("CHRONO_TOOL_CHANNEL");
    for (format, code, diagnostic) in [
        (
            "tab",
            1,
            format!("SHA-256 mismatch for {}\n", binary.display()),
        ),
        ("failed", 17, "read failed\n".to_owned()),
    ] {
        let failed = cmd.env("FIXTURE_SUM_FORMAT", format).output().unwrap();
        assert_eq!(failed.status.code(), Some(code), "{failed:?}");
        assert!(failed.stdout.is_empty());
        assert_eq!(failed.stderr, diagnostic.as_bytes());
        assert_eq!(fs::read(&receipt).unwrap(), b"previous receipt");
        assert!(!harness.join("bin").exists());
    }
    cmd.env_remove("FIXTURE_SUM_FORMAT");
    fs::remove_file(stage.path().join("sha256sum")).unwrap();
    let no_digest = cmd.output().unwrap();
    assert_eq!(no_digest.status.code(), Some(127));
    assert_eq!(no_digest.stderr, missing_command("shasum", 89).as_bytes());
    assert_eq!(fs::read(&receipt).unwrap(), b"previous receipt");
    symlink(fixture, stage.path().join("shasum")).unwrap();
    let failed = cmd.env("CHRONO_FAIL_MISE", "1").output().unwrap();
    assert_eq!(failed.status.code(), Some(9), "{failed:?}");
    assert_eq!(failed.stderr, b"fixture install failed\n");
    assert_eq!(fs::read(&receipt).unwrap(), b"previous receipt");
    assert!(!harness.join("bin").exists());
    let missing_jq = cmd
        .env_remove("CHRONO_FAIL_MISE")
        .env("FIXTURE_SUM_FORMAT", "bare")
        .output()
        .unwrap();
    cmd.env_remove("FIXTURE_SUM_FORMAT");
    assert_eq!(missing_jq.status.code(), Some(127));
    assert!(missing_jq.stdout.is_empty());
    let expected = if cfg!(target_os = "macos") {
        "custom/install.sh: line 263: jq: command not found\n"
    } else {
        "custom/install.sh: 263: jq: not found\n"
    };
    assert_eq!(missing_jq.stderr, expected.as_bytes());
    assert!(harness.join("bin").is_dir());
    assert!(!receipt.exists());
    symlink(
        env!("CARGO_BIN_EXE_distribution-transport-fixture"),
        stage.path().join("jq"),
    )
    .unwrap();
    let unreadable = cmd.env("FIXTURE_JQ_READ_ERROR", "1").output().unwrap();
    assert_eq!(unreadable.status.code(), Some(2));
    assert!(unreadable.stdout.is_empty());
    assert_eq!(
        unreadable.stderr,
        b"jq: error: Could not open file .chrono-harness/config.json: No such file or directory\n"
    );
    assert!(!receipt.exists());
    assert!(!harness.join("bin/fixture").exists());
    cmd.env_remove("FIXTURE_JQ_READ_ERROR");
    let invalid = cmd.env_remove("CHRONO_FAIL_MISE").output().unwrap();
    assert_eq!(invalid.status.code(), Some(5), "{invalid:?}");
    assert_eq!(
        invalid.stderr,
        b"jq: error (at .chrono-harness/config.json:4): Cannot iterate over null (null)\n"
    );
    assert!(harness.join("bin").is_dir());
    assert!(!receipt.exists());
    // Read the entire selection before binding its first valid program.
    fs::write(
        &registry,
        "{\"tools\":[{\"program\":\".chrono-harness/bin/fixture\"},\nfalse, null]}\n\n",
    )
    .unwrap();
    let rejected = cmd.output().unwrap();
    assert_eq!(rejected.status.code(), Some(5));
    assert!(rejected.stdout.is_empty());
    assert_eq!(
        rejected.stderr,
        b"jq: error (at .chrono-harness/config.json:2): Cannot index boolean with string \"program\"\n"
    );
    assert!(!harness.join("bin/fixture").exists());
    assert!(!receipt.exists());
    save(
        &registry,
        &json!({"tools":[{"program":"system"},{"program":".chrono-harness/bin/fixture"},{"program":".chrono-harness/bin/nested/invalid"}]}),
    );
    fs::remove_file(stage.path().join("cat")).unwrap();
    let no_cat = cmd.output().unwrap();
    assert_eq!(no_cat.status.code(), Some(127));
    assert_eq!(no_cat.stderr, missing_command("cat", 70).as_bytes());
    assert!(!receipt.exists());
    assert!(!harness.join("bin/fixture").exists());
    symlink(fixture, stage.path().join("cat")).unwrap();
    let invalid = cmd.env("FIXTURE_CAT_LF", "yes").output().unwrap();
    assert_eq!(invalid.status.code(), Some(1));
    assert_eq!(
        invalid.stderr,
        b"Invalid registered executable: .chrono-harness/bin/nested/invalid\n"
    );
    assert_eq!(fs::read_link(harness.join("bin/fixture")).unwrap(), binary);
}

#[test]
fn cold_start_command_locations_are_independent_of_the_receipt_format() {
    let root = tempdir().unwrap();
    let empty_path = root.path().join("empty");
    fs::create_dir(&empty_path).unwrap();
    let request = root.path().join("request.json");
    let entry = ".chrono-harness/install-tools.sh";
    let policy = "./.chrono-harness/install-policy.sh";
    for selection in ["receipt", "mise-overlay"] {
        let plan = json!({
            "selection": selection, "bind_registered": false,
            "channel_definition": policy, "command_lines": {"channel": 7, "platform": 8},
            "tools": [{"command": "fixture", "repository": "example/project", "selector": "pinned"}],
            "resolver": {"version": "unused", "linux_sha256": "", "macos_sha256": ""}
        });
        fs::write(&request, serde_json::to_vec(&plan).unwrap()).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
        cmd.args(["install-mise", "--host-root"])
            .arg(root.path())
            .args(["--request", "request.json"])
            .env("CHRONO_PUBLIC_SH_ENTRY", entry)
            .env("PATH", &empty_path);
        let platform = if cfg!(target_os = "macos") {
            format!("{entry}: line 8: uname: command not found\n")
        } else {
            format!("{entry}: 8: uname: not found\n")
        };
        let channel = if cfg!(target_os = "macos") {
            format!("{policy}: line 7: grep: command not found\n")
        } else {
            format!("{entry}: 7: grep: not found\n")
        };
        for (selector, expected) in [
            (
                "bad-selector",
                format!(
                    "{channel}CHRONO_TOOL_CHANNEL expects stable, preview or an exact v tag.\n"
                ),
            ),
            (
                "stable",
                format!("{platform}{platform}Unsupported installation platform.\n"),
            ),
            ("", String::from("Invalid CHRONO_TOOL_CHANNEL.\n")),
        ] {
            let output = cmd.env("CHRONO_TOOL_CHANNEL", selector).output().unwrap();
            assert_eq!(output.status.code(), Some(1), "{selection}: {selector}");
            assert!(output.stdout.is_empty());
            assert_eq!(
                output.stderr,
                expected.as_bytes(),
                "{selection}: {selector}"
            );
        }
        assert!(!root.path().join(".chrono-harness/state").exists());
        assert!(!root.path().join(".config/mise/conf.d").exists());
    }
}

#[test]
fn registered_copier_queries_preserve_failure_order_and_existing_selection() {
    let stage = tempdir().unwrap();
    let host = stage.path().join("checkout");
    let harness = host.join(".chrono-harness");
    let tools = shell_tools(stage.path());
    let receipt = harness.join("state/tool-selection/versions.toml");
    fs::create_dir_all(receipt.parent().unwrap()).unwrap();
    fs::write(&receipt, b"previous selection").unwrap();
    let selected = ".chrono-harness/selected file.json";
    let selected_file = host.join(selected);
    symlink(&host, harness.join("link")).unwrap();
    symlink("absent", host.join("叶")).unwrap();
    fs::write(harness.join("config.json"), b"{}").unwrap();
    let entry = ".chrono-harness/install-tools.sh";
    let fixture = env!("CARGO_BIN_EXE_distribution-transport-fixture");
    let log = stage.path().join("calls");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    cmd.args(["install-mise", "--host-root"])
        .arg(&host)
        .args(["--request", ".chrono-harness/request.json"])
        .env_remove("CHRONO_TOOL_CHANNEL")
        .env("PATH", &tools)
        .env("CHRONO_MISE_FIXTURE", stage.path())
        .env("CHRONO_PUBLIC_SH_ENTRY", entry);
    for (format, linux, macos, programs) in
        [("mise-overlay", 11, 18, 26), ("receipt", 105, 112, 120)]
    {
        save(
            &harness.join("request.json"),
            &json!({
                "selection":format, "bind_registered":true,
                "registry_commands":{"selector_linux":linux,"selector_macos":macos,"programs":programs},
                "tools":[{"command":"fixture","repository":"example/project","selector":"pinned"}],
                "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}
            }),
        );
        let missing = cmd.output().unwrap();
        let diagnostic = if cfg!(target_os = "macos") {
            format!("{entry}: line {macos}: jq: command not found\n")
        } else {
            format!("{entry}: {linux}: jq: not found\n")
        };
        assert_eq!(missing.status.code(), Some(127));
        assert_eq!(missing.stderr, diagnostic.as_bytes());
        assert!(missing.stdout.is_empty());
        symlink(fixture, tools.join("jq")).unwrap();
        for (path, calls, status, stderr) in [
            (None, 1, 5, "fixture selector rejected config\n"),
            (
                Some("../elsewhere"),
                1,
                1,
                "Invalid host config path: ../elsewhere\n",
            ),
            (
                Some(".chrono-harness/link/absent"),
                1,
                1,
                "Symbolic link in host config path: .chrono-harness/link\n",
            ),
            (
                Some(".chrono-harness/link/叶"),
                1,
                1,
                "Symbolic link in host config path: .chrono-harness/link/叶\n",
            ),
            (
                Some(".chrono-harness/link/./叶"),
                1,
                1,
                "Invalid host config path: .chrono-harness/link/./叶\n",
            ),
            (
                Some(".chrono-harness//leaf"),
                1,
                1,
                "Invalid host config path: .chrono-harness//leaf\n",
            ),
            (
                Some(".chrono-harness/"),
                1,
                1,
                "Invalid host config path: .chrono-harness/\n",
            ),
            (
                Some(".chrono-harness/absent"),
                1,
                1,
                "Expected a regular host config: .chrono-harness/absent\n",
            ),
            (Some(selected), 2, 4, ""),
            (Some(selected), 2, 23, "fixture could not read programs\n"),
        ] {
            cmd.env_remove("FIXTURE_REGISTRY_PATH");
            if let Some(path) = path {
                cmd.env("FIXTURE_REGISTRY_PATH", path);
            }
            fs::write(&selected_file, if status == 23 { "invalid" } else { "" }).unwrap();
            fs::write(&log, b"").unwrap();
            let result = cmd.output().unwrap();
            assert_eq!(result.status.code(), Some(status), "{result:?}");
            assert_eq!(result.stderr, stderr.as_bytes());
            assert!(result.stdout.is_empty());
            assert_eq!(fs::read_to_string(&log).unwrap().lines().count(), calls);
            assert_eq!(fs::read(&receipt).unwrap(), b"previous selection");
            assert!(!harness.join("bin").exists());
        }
        fs::remove_file(tools.join("jq")).unwrap();
    }
}

#[cfg(test)]
#[test]
fn registered_bindings_consume_recorded_paths_in_order_and_stop_after_publication() {
    let stage = tempdir().unwrap();
    let base = stage.path().canonicalize().unwrap();
    let host = base.join("host");
    let harness = host.join(".chrono-harness");
    let bin = harness.join("bin");
    fs::create_dir_all(host.join(".config/mise/conf.d")).unwrap();
    fs::create_dir_all(&harness).unwrap();
    let selected = ".chrono-harness/selected file.json";
    save(&harness.join("config.json"), &json!({}));
    save(
        &harness.join("request.json"),
        &json!({
            "selection":"receipt", "bind_registered":true,
            "registry_commands":{"selector_linux":105,"selector_macos":112,"programs":120},
            "command_lines":{"record_mise":123,"verified_path":75,"link":132},
            "tools":[{"command":"fixture","repository":"example/fixture","selector":"preview"}],
            "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}
        }),
    );
    let digest = hex::encode(Sha256::digest(b"verified"));
    fs::write(base.join("fixture"), b"verified").unwrap();
    let pins = base.join("fixed.toml");
    fs::write(&pins,format!("[tools.\"http:fixture\"]\nversion=\"1.2.3\"\n[tools.\"http:fixture\".platforms]\nlinux-x64={{checksum=\"sha256:{digest}\"}}\nmacos-arm64={{checksum=\"sha256:{digest}\"}}\n")).unwrap();
    let receipt = harness.join("state/tool-selection/versions.toml");
    let expected = format!("fixture = [\"1.2.3\", \"sha256:{digest}\", \"sha256:{digest}\"]\n");
    let skipped = shell_tools(&base);
    fs::write(skipped.join("mise"), b"not executable").unwrap();
    for name in ["jq", "mise", "realpath", "cat", "ln"] {
        symlink(
            env!("CARGO_BIN_EXE_distribution-transport-fixture"),
            base.join(name),
        )
        .unwrap();
    }
    let targets = [
        base.join("actual\nmise\r"),
        base.join("ambient/verus"),
        base.join("fixture"),
    ];
    let log = base.join("calls");
    for (case, code, stderr, linked) in [
        ("link", 29, "cannot link .chrono-harness/bin/verus\n", 1),
        ("cat", 17, "cannot read recorded path\n", 0),
        (
            "regular",
            1,
            "Cannot bind the installed tool over .chrono-harness/bin/verus\n",
            1,
        ),
        (
            "invalid",
            1,
            "Invalid registered executable: .chrono-harness/bin/a/b\n",
            1,
        ),
        (
            "directory",
            1,
            "Cannot bind installed tools through symbolic link .chrono-harness/bin\n",
            0,
        ),
        ("realpath", 0, "realpath failed after output\n", 3),
        ("ok", 0, "", 3),
    ] {
        let middle = if case == "invalid" { "a/b" } else { "verus" };
        save(
            &host.join(selected),
            &json!({"tools":[{"program":".chrono-harness/bin/mise"},{"program":"unselected"},
            {"program":format!(".chrono-harness/bin/{middle}")},{"program":".chrono-harness/bin/fixture"}]}),
        );
        fs::write(&log, b"").unwrap();
        if receipt.exists() {
            fs::write(&receipt, b"previous").unwrap();
        }
        if case == "directory" {
            symlink(&skipped, &bin).unwrap();
        } else {
            fs::create_dir(&bin).unwrap();
            if case == "regular" {
                fs::write(bin.join("verus"), b"keep").unwrap();
            }
            if case == "ok" {
                symlink("old", bin.join("fixture")).unwrap();
            }
        }
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
        cmd.args(["install-mise", "--host-root"])
            .arg(&host)
            .args(["--request", ".chrono-harness/request.json"])
            .env_remove("CHRONO_TOOL_CHANNEL")
            .env("PATH", std::env::join_paths([&skipped, &base]).unwrap())
            .env("CHRONO_CI_FIXED_PINS", &pins)
            .env("CHRONO_MISE_FIXTURE", &base)
            .env("FIXTURE_REGISTRY_PATH", selected)
            .env("FIXTURE_CAT_LF", "1")
            .env("CHRONO_PUBLIC_SH_ENTRY", ".chrono-harness/install-tools.sh");
        match case {
            "link" => {
                cmd.env("FIXTURE_LINK_FAIL", ".chrono-harness/bin/verus");
            }
            "cat" => {
                cmd.env("FIXTURE_READ_FAIL", "1");
            }
            "realpath" => {
                cmd.env("FIXTURE_REALPATH_FAIL", "1");
            }
            _ => (),
        }
        let result = cmd.output().unwrap();
        assert_eq!(result.status.code(), Some(code), "{case} {result:?}");
        assert_eq!(String::from_utf8(result.stderr).unwrap(), stderr, "{case}");
        assert!(result.stdout.is_empty());
        assert_eq!(fs::read_to_string(&receipt).unwrap(), expected);
        let calls: Vec<(String, Vec<String>)> = fs::read_to_string(&log)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(calls[0].0, "jq");
        assert_eq!(calls[1].0, "jq");
        assert_eq!(calls.iter().filter(|(name, _)| name == "jq").count(), 2);
        let links: Vec<_> = calls.iter().filter(|(name, _)| name == "ln").collect();
        assert_eq!(links.len(), linked + usize::from(case == "link"));
        for (index, name) in ["mise", "verus", "fixture"].iter().enumerate() {
            if let Some((_, args)) = links.get(index) {
                assert_eq!(
                    *args,
                    [
                        "-sfn".to_string(),
                        targets[index].display().to_string(),
                        format!(".chrono-harness/bin/{name}")
                    ]
                );
            }
            let dest = bin.join(name);
            if index < linked {
                assert_eq!(fs::read_link(dest).unwrap(), targets[index]);
            } else if case == "regular" && index == 1 {
                assert_eq!(fs::read(dest).unwrap(), b"keep");
            } else if case != "directory" {
                assert!(dest.symlink_metadata().is_err());
            }
        }
        let observed: Vec<_> = calls
            .iter()
            .filter_map(|(name, args)| match name.as_str() {
                "realpath" | "ln" => Some(name.as_str()),
                "cat" => Some(Path::new(&args[0]).file_name().unwrap().to_str().unwrap()),
                "mise" if args[0] == "which" => {
                    assert_eq!(args, &["which", "verus"]);
                    Some("which")
                }
                _ => None,
            })
            .collect();
        let sequence = [
            "realpath",
            "mise.path",
            "ln",
            "which",
            "ln",
            "fixture.path",
            "ln",
        ];
        let count = match case {
            "directory" => 0,
            "cat" => 2,
            "regular" | "invalid" => 3,
            "link" => 5,
            _ => 7,
        };
        assert_eq!(observed, &sequence[..count], "{case}");
        if case == "directory" {
            assert_eq!(fs::read_link(&bin).unwrap(), skipped);
            assert_eq!(fs::read(skipped.join("mise")).unwrap(), b"not executable");
            fs::remove_file(&bin).unwrap();
        } else {
            fs::remove_dir_all(&bin).unwrap();
        }
    }
}

#[test]
fn copier_work_directory_and_settings_failures_keep_the_original_receipt() {
    let stage = tempdir().unwrap();
    let host = stage.path().canonicalize().unwrap().join("host");
    let config = host.join(".config/mise/conf.d");
    let receipt = host.join(".chrono-harness/state/tool-selection/versions.toml");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(receipt.parent().unwrap()).unwrap();
    fs::write(&receipt, b"old receipt").unwrap();
    let tools = shell_tools(stage.path());
    let fixture = env!("CARGO_BIN_EXE_distribution-transport-fixture");
    let entry = ".chrono-harness/install-tools.sh";
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    cmd.args(["install-mise", "--host-root"])
        .arg(&host)
        .args(["--request", "request.json"])
        .env("PATH", &tools)
        .env("CHRONO_PUBLIC_SH_ENTRY", entry)
        .env("CHRONO_MISE_FIXTURE", stage.path())
        .env_remove("CHRONO_CI_FIXED_PINS")
        .env_remove("CHRONO_TOOL_CHANNEL");
    let missing = |line: u64, name: &str| {
        if cfg!(target_os = "macos") {
            format!("{entry}: line {line}: {name}: command not found\n")
        } else {
            format!("{entry}: {line}: {name}: not found\n")
        }
    };
    for (selection, work, settings, cleanup) in
        [("mise-overlay", 33, 43, 36), ("receipt", 127, 139, 130)]
    {
        save(
            &host.join("request.json"),
            &json!({"selection": selection, "bind_registered":false,
                "command_lines":{"work": work,"cleanup_work":cleanup,"fixed_pins":138}, "mise_settings_line":settings,
                "tools":[{"command":"fixture","repository":"example/project","selector":"pinned"}],
                "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}
            }),
        );
        let result = cmd.output().unwrap();
        assert_eq!(result.status.code(), Some(127));
        assert_eq!(result.stderr, missing(work, "mktemp").as_bytes());
        assert_eq!(fs::read_dir(&config).unwrap().count(), 0);
        symlink(fixture, tools.join("mktemp")).unwrap();
        symlink(fixture, tools.join("rm")).unwrap();
        let temp_error = cmd.env("FIXTURE_MKTEMP_ERROR", "1").output().unwrap();
        assert_eq!(temp_error.status.code(), Some(12));
        assert_eq!(temp_error.stderr, b"mktemp fixture failure\n");
        cmd.env_remove("FIXTURE_MKTEMP_ERROR");
        let settings_error = cmd.output().unwrap();
        assert_eq!(settings_error.status.code(), Some(127));
        assert_eq!(settings_error.stderr, missing(settings, "mise").as_bytes());
        if selection == "receipt" {
            let pins_error = cmd
                .env("CHRONO_CI_FIXED_PINS", "pins.toml")
                .output()
                .unwrap();
            assert_eq!(pins_error.status.code(), Some(127));
            assert_eq!(pins_error.stderr, missing(138, "cat").as_bytes());
            cmd.env_remove("CHRONO_CI_FIXED_PINS");
        }
        symlink(fixture, tools.join("mise")).unwrap();
        let interrupted = cmd
            .env("FIXTURE_INTERRUPT_INSTALL", "TERM")
            .output()
            .unwrap();
        assert_eq!(interrupted.status.code(), Some(1));
        assert!(interrupted.stdout.is_empty() && interrupted.stderr.is_empty());
        cmd.env_remove("FIXTURE_INTERRUPT_INSTALL");
        assert_eq!(fs::read_dir(&config).unwrap().count(), 0);
        assert_eq!(fs::read(&receipt).unwrap(), b"old receipt");
        for file in ["mktemp", "rm", "mise"] {
            fs::remove_file(tools.join(file)).unwrap();
        }
    }
}

#[test]
fn inherited_ignore_and_restoration_survive_success_and_interruption() {
    let temp = tempdir().unwrap();
    let host = temp.path().canonicalize().unwrap();
    let config = host.join(".config/mise/conf.d");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(host.join(".chrono-harness")).unwrap();
    let tools = shell_tools(&host);
    let fixture = env!("CARGO_BIN_EXE_distribution-transport-fixture");
    for name in ["mktemp", "mise", "rm"] {
        symlink(fixture, tools.join(name)).unwrap();
    }
    save(
        &host.join("request.json"),
        &json!({
            "selection":"receipt", "bind_registered":false,
            "command_lines":{"work":33, "cleanup_work":36}, "mise_settings_line":43,
            "tools":[{"command":"fixture","repository":"example/project","selector":"pinned"}],
            "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}
        }),
    );
    let calls = host.join("calls");
    for (signal, code) in [("INT", 0), ("TERM", 1), ("HUP", 1)] {
        fs::write(&calls, "").unwrap();
        let output = Command::new(fixture)
            .args(["trap-scope", "--host-root"])
            .arg(&host)
            .args(["--request", "request.json"])
            .env_clear()
            .env("PATH", &tools)
            .env("CHRONO_MISE_FIXTURE", &host)
            .env("FIXTURE_INTERRUPT_INSTALL", signal)
            .env("FIXTURE_DISABLED", r#"["http:fixture"]"#)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{signal}: {output:?}");
        assert!(
            output.stdout.is_empty() && output.stderr.is_empty(),
            "{output:?}"
        );
        let log: Vec<Value> = fs::read_to_string(&calls)
            .unwrap()
            .lines()
            .map(|row| serde_json::from_str(row).unwrap())
            .collect();
        assert_eq!(log.len(), if code == 0 { 4 } else { 3 }, "{log:?}");
        assert_eq!(
            log[0],
            json!(["mktemp", ["-d", config.join(".chrono-install.XXXXXXXX")]])
        );
        assert_eq!(
            log[1],
            json!(["mise", ["settings", "get", "disable_tools"]])
        );
        let cleanup = log.last().unwrap();
        let work = Path::new(cleanup[1][2].as_str().unwrap());
        assert_eq!(work.parent(), Some(config.as_path()));
        if code == 0 {
            assert_eq!(log[2], json!(["mise", ["-C", work, "install"]]));
        }
        assert_eq!(*cleanup, json!(["rm", ["-rf", "--", work]]));
        assert!(!work.exists());
    }
}

#[test]
fn mise_paths_follow_the_command_and_the_export_point() {
    use std::os::unix::ffi::OsStrExt;
    let temp = tempdir().unwrap();
    let host = temp.path().join("host");
    let config = host.join(".config/mise/conf.d");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(host.join(".chrono-harness")).unwrap();
    let host = host.canonicalize().unwrap();
    let config = config.canonicalize().unwrap();
    let stage = shell_tools(temp.path());
    for name in ["mktemp", "mise", "rm"] {
        symlink(
            env!("CARGO_BIN_EXE_distribution-transport-fixture"),
            stage.join(name),
        )
        .unwrap();
    }
    let calls = temp.path().join("calls");
    let a = Some(b"a:\xff".as_slice());
    let b = Some(b"b:\xfe".as_slice());
    let empty = Some(b"".as_slice());
    for (mode, settings, version, old, prior) in [
        ("receipt", false, false, a, b),
        ("receipt", true, true, b, a),
        ("mise-overlay", true, false, None, empty),
        ("mise-overlay", false, true, empty, None),
    ] {
        let mut request = json!({
            "selection":mode, "bind_registered":false,
            "command_lines":{"work":33, "cleanup_work":36},
            "tools":[{"command":"fixture","repository":"example/project","selector":"pinned"}],
            "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}
        });
        if settings {
            request["mise_settings_line"] = json!(43);
        }
        if version {
            request["command_lines"]["version"] = json!(100);
        }
        save(&host.join("request.json"), &request);
        fs::write(&calls, "").unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
        cmd.args(["install-mise", "--host-root"])
            .arg(&host)
            .args(["--request", "request.json"])
            .env_clear()
            .env("PATH", &stage)
            .env("CHRONO_MISE_FIXTURE", temp.path())
            .env("FIXTURE_MISE_PATHS", "1")
            .env("FIXTURE_DISABLED", r#"["http:fixture"]"#);
        for (key, input) in [
            ("MISE_IGNORED_CONFIG_PATHS", old),
            ("MISE_TRUSTED_CONFIG_PATHS", prior),
        ] {
            if let Some(bytes) = input {
                cmd.env(key, std::ffi::OsStr::from_bytes(bytes));
            }
        }
        let output = cmd.output().unwrap();
        assert!(
            output.status.success() && output.stderr.is_empty() && output.stdout.is_empty(),
            "{output:?}"
        );
        let log: Vec<Value> = fs::read_to_string(&calls)
            .unwrap()
            .lines()
            .map(|row| serde_json::from_str(row).unwrap())
            .collect();
        assert_eq!(log.len(), 4, "{log:?}");
        let work = Path::new(log[2][1][1].as_str().unwrap());
        assert_eq!(work.parent(), Some(config.as_path()));
        let inherited = json!([old, prior]);
        let legacy = config.join("zz-chrono-harness-resolved.toml");
        let selected = config.join("selected-chrono-harness.toml");
        let ignored = [
            old,
            Some(legacy.as_os_str().as_bytes()),
            (mode == "receipt").then_some(selected.as_os_str().as_bytes()),
        ];
        let trusted = [Some(work.as_os_str().as_bytes()), prior];
        let paths = |list: &[Option<&[u8]>]| {
            list.iter()
                .copied()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(&b':')
        };
        let local = json!([paths(&ignored), paths(&trusted)]);
        assert_eq!(
            log[0],
            json!([
                "mktemp",
                ["-d", config.join(".chrono-install.XXXXXXXX")],
                host,
                inherited
            ])
        );
        assert_eq!(
            log[1],
            json!([
                "mise",
                ["settings", "get", "disable_tools"],
                host,
                if settings { &inherited } else { &local }
            ])
        );
        assert_eq!(
            log[2],
            json!(["mise", ["-C", work, "install"], host, local])
        );
        assert_eq!(
            log[3],
            json!([
                "rm",
                ["-rf", "--", work],
                host,
                if version { &local } else { &inherited }
            ])
        );
        assert!(!work.exists());
    }
}

#[test]
fn copier_recipe_queries_and_checksum_file_use_the_registered_shell_commands() {
    let temp = tempdir().unwrap();
    let host = temp.path().join("host");
    let config = host.join(".config/mise/conf.d");
    let stage = shell_tools(temp.path());
    let fixture = env!("CARGO_BIN_EXE_distribution-transport-fixture");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(host.join(".chrono-harness")).unwrap();
    for name in ["mktemp", "mise"] {
        symlink(fixture, stage.join(name)).unwrap();
    }
    // Let cleanup fail to inspect the files the failed selection has already produced.
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chrono-distribution-test-cli"));
    cmd.args(["install-mise", "--host-root"])
        .arg(&host)
        .args(["--request", "request.json"])
        .env("PATH", &stage)
        .env("CHRONO_MISE_FIXTURE", temp.path())
        .env("CHRONO_PUBLIC_SH_ENTRY", "public.sh")
        .env_remove("CHRONO_CI_FIXED_PINS")
        .env_remove("CHRONO_TOOL_CHANNEL")
        .env("FIXTURE_CONFIG_ERROR", "1");
    for (selection, data) in [("mise-overlay", false), ("receipt", true)] {
        save(
            &host.join("request.json"),
            &json!({
                "selection":selection,"bind_registered":false,"mise_settings_line":43,
                "command_lines":{"work":33,"version":100,"checksum":101,"cleanup_work":36},
                "tools":[{"command":"fixture","repository":"example/project","selector":"pinned"}],
                "resolver":{"version":"unused","linux_sha256":"","macos_sha256":""}
            }),
        );
        fs::write(temp.path().join("calls"), "").unwrap();
        let result = cmd.output().unwrap();
        let cleanup = if cfg!(target_os = "macos") {
            "public.sh: line 36: rm: command not found\n"
        } else {
            "public.sh: 36: rm: not found\n"
        };
        assert_eq!(result.status.code(), Some(127));
        assert_eq!(
            result.stderr,
            format!("config read failed\n{cleanup}").as_bytes()
        );
        assert!(result.stdout.is_empty());
        let calls = fs::read_to_string(temp.path().join("calls")).unwrap();
        let calls: Vec<Value> = calls
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(calls.len(), 3);
        assert_eq!(
            calls[2],
            json!([
                "mise",
                [
                    "config",
                    "get",
                    "--file",
                    config.canonicalize().unwrap().join("chrono-harness.toml"),
                    "tools.\"http:fixture\".version"
                ]
            ])
        );
        let scratch = fs::read_dir(&config)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(fs::read(scratch.join("checksums")).unwrap(), b"");
        assert_eq!(fs::read(scratch.join("mise.toml")).unwrap(), b"");
        assert_eq!(scratch.join("versions.toml").exists(), data);
        fs::remove_dir_all(scratch).unwrap();
    }
}
