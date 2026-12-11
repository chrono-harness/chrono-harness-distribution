use std::{
    env, fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

fn run(command: &mut Command, expected: i32) -> Output {
    let output = command.output().expect("start registered operation");
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{command:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn download(root: &Path, repo: &str, tag: &str, asset: &str, digest: &str) -> PathBuf {
    let path = root.join(asset);
    run(
        Command::new("gh")
            .args([
                "release",
                "download",
                tag,
                "--repo",
                repo,
                "--pattern",
                asset,
                "--output",
            ])
            .arg(&path),
        0,
    );
    let output = run(Command::new("sha256sum").arg(&path), 0);
    let line = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        line.split_ascii_whitespace().next(),
        Some(digest),
        "{asset}"
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    println!("verified {repo}@{tag} {asset} {digest}");
    path
}

fn launch(script: &Path, host: &Path, scratch: &Path, opts: &[&str], expected: i32) -> Output {
    let mut process = Command::new("/bin/sh");
    process
        .current_dir("/")
        .env("TMPDIR", scratch)
        .env("PATH", "/usr/bin:/bin")
        .args(["-s", "--", "--host-root"])
        .arg(host)
        .args(opts)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = process.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&fs::read(script).unwrap())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{script:?} {opts:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_dir(scratch).unwrap().count(),
        0,
        "launcher left temporary files"
    );
    output
}

fn exercise(producer: &Path, seed: &Path, tool: &Path, root: &Path, native: bool) {
    let assets = root.join("assets");
    let source = root.join("source");
    let package = root.join("package");
    let host = root.join("host with spaces");
    let scratch = root.join("temporary files");
    for directory in [&assets, &host, &scratch] {
        fs::create_dir_all(directory).unwrap();
    }
    fs::copy(seed, assets.join("seed")).unwrap();
    fs::copy(tool, assets.join("tool")).unwrap();
    let plan = root.join("plan.json");
    fs::write(&plan, r#"{"schema":"chrono-release-plan/v1","version":"1.0.0","assets":{"chrono-distribution":"seed","chrono-host-release":"tool"}}"#).unwrap();
    run(
        Command::new(producer)
            .args(["pack", "--root", ".", "--asset-root"])
            .arg(&assets)
            .arg("--plan")
            .arg(&plan)
            .arg("--output")
            .arg(&source),
        0,
    );
    run(
        Command::new(producer)
            .args(["assemble", "--input"])
            .arg(&source)
            .arg("--output")
            .arg(&package)
            .arg("--source-dir")
            .arg(&source),
        0,
    );
    let manifest = source.join("release.json");
    fs::copy(package.join("release.json"), &manifest).unwrap();
    let script = package.join("install.sh");
    assert_eq!(
        fs::read_to_string(&script)
            .unwrap()
            .contains("\"$installer\" launch-release-v1"),
        native
    );
    if native {
        let rendered = fs::read_to_string(&script).unwrap();
        assert!(!rendered.contains("adopt_manifest()"));
        assert!(!rendered.contains("install_tools()"));
    }
    let options = ["--tool", "chrono-host-release"];
    for _ in 0..2 {
        let output = launch(&script, &host, &scratch, &options, 0);
        assert!(String::from_utf8(output.stdout)
            .unwrap()
            .contains("chrono-install-result/v1"));
    }
    let lock = host.join(".chrono-harness/distribution.json");
    let old_lock = fs::read(&lock).unwrap();
    let installed = host.join(".chrono-harness/bin/chrono-host-release");
    let tool_bytes = fs::read(tool).unwrap();
    let locked = host.join(".chrono-harness/install.sh");
    let output = launch(&locked, &host, &scratch, &[], 0);
    assert_eq!(String::from_utf8(output.stdout).unwrap().lines().count(), 1);
    assert_eq!(fs::read(&installed).unwrap(), tool_bytes);
    let identity = fs::read(&manifest).unwrap();
    let mut bad_digest = identity.clone();
    bad_digest[0] ^= 1;
    for bytes in [&identity[..identity.len() - 1], &bad_digest] {
        fs::write(&manifest, bytes).unwrap();
        let output = launch(&script, &host, &scratch, &options, 1);
        assert!(String::from_utf8(output.stderr)
            .unwrap()
            .contains("integrity mismatch:"));
        assert!(output.stdout.is_empty());
        assert_eq!(fs::read(&lock).unwrap(), old_lock);
        assert_eq!(fs::read(&installed).unwrap(), tool_bytes);
    }
    fs::write(&manifest, &identity).unwrap();
    let invalid = launch(&locked, &host, &scratch, &options, 1);
    assert!(String::from_utf8(invalid.stderr)
        .unwrap()
        .contains("--tool is only valid for release adoption"));
    let headers = root.join("last-page.headers");
    fs::write(&headers, b"HTTP/2 200\r\n\r\n").unwrap();
    let result = run(
        Command::new(&installed)
            .args(["resolve-install-v1", "--page-state"])
            .arg(headers),
        0,
    );
    assert_eq!(result.stdout, b"done\n");
    println!(
        "native={native} first=0 repeat=0 locked=0 bad_size=1 bad_digest=1 bad_arg=1 installed_page_state={}",
        String::from_utf8_lossy(&result.stdout).trim()
    );
}

fn main() {
    let (suffix, previous, current, payload) = match (env::consts::OS, env::consts::ARCH) {
        ("linux", "x86_64") => (
            "linux-x86_64",
            "8ce6094e1aec442517eab2e14290d0dc15abf94f659112ccbd168b48917c1e54",
            "08da00ef205d78fbe6737178ac28a22094af61cada0e93a659743760657da26c",
            "2b45bf955ca252da1d16459410d1a3844719beeddfd310b5e5179e3c1e5a5ffe",
        ),
        ("linux", "aarch64") => (
            "linux-aarch64",
            "3fd8234c4bb2b7ecd367a72e638bd3ef9ea9f5c2e5cdfc8e04994204ab37ae40",
            "2c56e4eb4ff34a1af98d38a627a45d4f10b77b17f105e7e7fa3b9c99dfa8e95c",
            "c5762f71203b9c037c8b7a3822341e66260291b807dea40ec0211f23066fbd9a",
        ),
        ("macos", "aarch64") => (
            "macos-aarch64",
            "4a8a655e761f9713c77528510c09361247cc486e7305e8b2b0a7ef949b8ac5e5",
            "9223646e96a13de52f300f4f31544ef4479da8e795abdc8050ccecec8e7eb292",
            "c9f82ac42e28ab1a8f785b5502baa8c52e31b8d17ac84bbcadc143b0f25f92ad",
        ),
        _ => panic!("unregistered processor"),
    };
    let root = PathBuf::from(env::var_os("RUNNER_TEMP").unwrap()).join("distribution-105");
    let old = root.join("alpha1");
    let new = root.join("alpha4");
    for path in [&old, &new] {
        fs::create_dir_all(path).unwrap();
    }
    let asset = format!("chrono-distribution-{suffix}");
    let repo = "chrono-harness/chrono-harness-distribution";
    let seed = download(&old, repo, "v0.1.11-alpha.1", &asset, previous);
    let producer = download(&new, repo, "v0.1.11-alpha.4", &asset, current);
    let tool = download(
        &root,
        "chrono-harness/chrono-harness-host-release",
        "v0.1.16-alpha.11",
        &format!("chrono-host-release-{suffix}"),
        payload,
    );
    exercise(&producer, &seed, &tool, &root.join("legacy"), false);
    exercise(&producer, &producer, &tool, &root.join("native"), true);
}
