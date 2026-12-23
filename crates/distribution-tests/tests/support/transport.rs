//! Rust command-boundary fixtures for the generated launcher, assets and HTTPS.
#![allow(unexpected_cfgs)]
#[cfg(not(verus_keep_ghost))]
use verus_builtin_macros::verus;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

verus! {
/// Process status emitted by the byte-transfer fixture for each scripted reply.
pub fn response_exit(success: bool, partial: bool) -> (exit: i32)
    ensures exit == (if partial { 18i32 } else if success { 0i32 } else { 22i32 }),
{
    if partial { 18 } else if success { 0 } else { 22 }
}
}

#[cfg(not(verus_keep_ghost))]
mod bootstrap;
#[cfg(not(verus_keep_ghost))]
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
    process,
};

#[cfg(not(verus_keep_ghost))]
fn check_trap_scope(args: &[String]) {
    // Only this isolated fixture process changes dispositions. Inspect them
    // before returning, since exec would reset caught signals.
    extern "C" fn prior(_: libc::c_int) {}
    let signals = [libc::SIGHUP, libc::SIGINT, libc::SIGTERM];
    let masks = [libc::SIGUSR1, libc::SIGUSR2, libc::SIGALRM];
    let observe = |signal| unsafe {
        let mut a: libc::sigaction = std::mem::zeroed();
        assert_eq!(libc::sigaction(signal, std::ptr::null(), &mut a), 0);
        (
            a.sa_sigaction,
            a.sa_flags,
            masks.map(|s| libc::sigismember(&a.sa_mask, s)),
        )
    };
    for (signal, mask) in signals.into_iter().zip(masks) {
        unsafe {
            let mut a: libc::sigaction = std::mem::zeroed();
            a.sa_sigaction = if signal == libc::SIGINT {
                libc::SIG_IGN
            } else {
                prior as *const () as libc::sighandler_t
            };
            a.sa_flags = if signal == libc::SIGHUP {
                libc::SA_RESTART
            } else {
                0
            };
            assert_eq!(libc::sigemptyset(&mut a.sa_mask), 0);
            assert_eq!(libc::sigaddset(&mut a.sa_mask, mask), 0);
            assert_eq!(libc::sigaction(signal, &a, std::ptr::null_mut()), 0);
        }
    }
    let before = signals.map(observe);
    let result = chrono_distribution::mise_install::run(args);
    assert_eq!(signals.map(observe), before);
    if let Err(error) = result {
        assert!(error.message.is_none());
        process::exit(error.status.into());
    }
}

#[cfg(not(verus_keep_ghost))]
fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("trap-scope") {
        return check_trap_scope(&args[1..]);
    }
    if let Some(root) = env::var_os("COMPONENT_REPLAY_FIXTURE") {
        let root = Path::new(&root);
        assert_eq!(
            fs::read(root.join("github.env")).unwrap(),
            b"previous=value\n"
        );
        assert_eq!(
            &args[..5],
            [
                "--disable",
                "--fail",
                "--silent",
                "--show-error",
                "--location"
            ]
        );
        let url = &args[args.len() - 3];
        assert_eq!(args[args.len() - 2], "--output");
        let output = Path::new(args.last().unwrap());
        writeln!(
            fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(root.join("calls"))
                .unwrap(),
            "{url}"
        )
        .unwrap();
        if let Some(path) = url.strip_prefix("https://raw.githubusercontent.com/chrono-harness/") {
            let fields: Vec<_> = path.split('/').collect();
            assert_eq!(fields.len(), 3);
            assert_eq!(fields[2], "mise.toml");
            assert_eq!(args.len(), 8);
            let oid = match fields[0] {
                "first" => "1".repeat(40),
                "second" => "2".repeat(40),
                _ => panic!("unexpected component"),
            };
            assert_eq!(fields[1], oid);
            let dir = output.parent().unwrap();
            assert_eq!(
                dir.parent(),
                Some(Path::new(&env::var_os("RUNNER_TEMP").unwrap()))
            );
            assert!(
                dir.file_name()
                    .unwrap()
                    .as_encoded_bytes()
                    .starts_with(b"chrono-component-pins.")
            );
            if fields[0] == "second" && root.join("fail-fetch").exists() {
                process::exit(22);
            }
            fs::copy(root.join(fields[0]), output).unwrap();
        } else {
            assert_eq!(args.len(), 10);
            assert_eq!(&args[5..7], ["--header", "Cache-Control: no-cache"]);
            let name = output.file_name().unwrap().to_str().unwrap();
            let repository = if name == "helper" { "first" } else { name };
            assert_eq!(
                url,
                &format!(
                    "https://github.com/chrono-harness/{repository}/releases/download/v1/{name}?request={}",
                    output
                        .parent()
                        .unwrap()
                        .file_name()
                        .unwrap()
                        .to_str()
                        .unwrap()
                )
            );
            if name == "second" && env::var_os("FIXTURE_LAST_ASSET_FAIL").is_some() {
                process::exit(37);
            }
            fs::write(output, name).unwrap();
        }
        return;
    }
    if let Some(log) = env::var_os("CHRONO_ACTION_CURL_LOG") {
        assert_eq!(
            &args[..7],
            [
                "--disable",
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--header",
                "Cache-Control: no-cache"
            ]
        );
        assert_eq!(args[8], "--output");
        let output = Path::new(&args[9]);
        let name = output.file_name().unwrap().to_str().unwrap();
        let run_dir = output
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        assert_eq!(
            args[7],
            format!("https://example.invalid/{name}?request={run_dir}")
        );
        let mut log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .unwrap();
        writeln!(log, "{name}").unwrap();
        if let Ok(status) = env::var("CHRONO_ACTION_CURL_FAILURE") {
            process::exit(status.parse().unwrap());
        }
        fs::write(output, name.as_bytes()).unwrap();
        return;
    }
    if let Some(directory) = env::var_os("CHRONO_MISE_FIXTURE") {
        let name = env::args_os().next().unwrap();
        let name = Path::new(&name).file_name().unwrap().to_str().unwrap();
        return fixture_install_command(name, &args, Path::new(&directory));
    }
    if args.first().map(String::as_str) == Some("bootstrap") {
        process::exit(bootstrap::dispatch(&args[1..]));
    }
    if args.first().map(String::as_str) == Some("asset") {
        return asset(&args[1..]);
    }
    if let Ok(directory) = env::var("CHRONO_FIXTURE_PUBLISHED") {
        return published_request(&args, Path::new(&directory));
    }
    if let Ok(directory) = env::var("CHRONO_FIXTURE_ASSET_REQUESTS") {
        return request_asset(&args, Path::new(&directory));
    }
    let expected = [
        "--disable",
        "--fail",
        "--location",
        "--silent",
        "--show-error",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "30",
        "--max-time",
        "300",
        "--output",
    ];
    assert_eq!(args[..14], expected);
    let url = match &args[15..] {
        [flag, url] if flag == "--url" => url,
        [flag, format, option, url]
            if flag == "--write-out" && format == "%{response_code}" && option == "--url" =>
        {
            url
        }
        _ => panic!("unexpected transport options"),
    };
    let member = url
        .strip_prefix("https://release.example.invalid/v1/")
        .unwrap();
    assert!(!member.contains('/'));
    if let Some(path) = env::var_os("CHRONO_FIXTURE_MANIFEST") {
        assert_eq!(member, "release.json");
        assert_eq!(args.len(), 17);
        assert_eq!(Path::new(&args[14]), Path::new(&path));
    }
    if env::var("CHRONO_FIXTURE_FAIL_MEMBER").as_deref() == Ok(member) {
        process::exit(37);
    }
    if let Ok(code) = env::var("CHRONO_FIXTURE_CURL_FAILURE") {
        process::exit(code.parse().unwrap());
    }
    let output = Path::new(&args[14]);
    let stage = output.parent().unwrap();
    if let Some(log) = env::var_os("CHRONO_FIXTURE_LEASE_LOG").filter(|_| {
        stage
            .parent()
            .is_some_and(|dir| dir.ends_with(".chrono-harness/distribution-work"))
    }) {
        use std::os::unix::fs::MetadataExt;
        let expected = fs::metadata(stage).unwrap();
        // The parent holds a reader too. Observe this child's descriptors before opening the stage.
        // stat("/dev/fd/N") may describe a device node. Ask the kernel about N itself.
        let inherited = fs::read_dir("/dev/fd").unwrap().any(|entry| {
            let name = entry.unwrap().file_name();
            let Ok(fd) = name.to_string_lossy().parse::<libc::c_int>() else {
                return false;
            };
            let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
            // SAFETY: fstat writes to a valid buffer and initializes it on success.
            let identity = unsafe {
                if libc::fstat(fd, stat.as_mut_ptr()) != 0 {
                    return false;
                }
                stat.assume_init()
            };
            (identity.st_dev as u64, identity.st_ino as u64) == (expected.dev(), expected.ino())
        });
        let busy = matches!(
            fs::File::open(stage).unwrap().try_lock(),
            Err(fs::TryLockError::WouldBlock)
        );
        let mut log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .unwrap();
        writeln!(log, "{member} {inherited} {busy}").unwrap();
        if env::var_os("CHRONO_FIXTURE_DIRECTORY").is_some() && member == "release.json" {
            fs::create_dir(output).unwrap();
            return;
        }
    }
    let source = env::var_os("CHRONO_FIXTURE_RELEASE").unwrap();
    fs::copy(Path::new(&source).join(member), output).unwrap();
}

#[cfg(not(verus_keep_ghost))]
fn request_asset(args: &[String], directory: &Path) {
    let calls = directory.join("calls");
    let mut recorded = fs::read_to_string(&calls).unwrap_or_default();
    let attempt = recorded.lines().count();
    let canonical = "https://github.com/example/project/releases/download/v1/input.json";
    let url = args.last().unwrap();
    if attempt == 0 {
        assert_eq!(url, canonical);
        assert!(!args.iter().any(|arg| arg == "--header"));
    } else {
        assert!(url.starts_with(&format!("{canonical}?chrono_refresh=")));
        assert!(!recorded.lines().any(|previous| previous == url));
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--header", "Cache-Control: no-cache"])
        );
    }
    recorded.push_str(url);
    recorded.push('\n');
    fs::write(calls, recorded).unwrap();
    let responses = fs::read_to_string(directory.join("responses")).unwrap();
    let status = responses.split_whitespace().nth(attempt).unwrap();
    let output = args.iter().position(|arg| arg == "--output").unwrap();
    fs::write(&args[output + 1], fs::read(directory.join("body")).unwrap()).unwrap();
    let partial = status == "partial";
    print!("{}", if partial { "200" } else { status });
    process::exit(response_exit(status == "200", partial));
}

#[cfg(not(verus_keep_ghost))]
fn asset(args: &[String]) {
    assert_eq!(
        args.len(),
        1,
        "asset fixture accepts only the installed path"
    );
    let bytes = fs::read(&args[0]).unwrap();
    let cases: &[(&[u8], &[u8], i32)] = &[
        (include_bytes!("../fixtures/alpha-v1.sh"), b"alpha-v1\n", 0),
        (include_bytes!("../fixtures/alpha-v2.sh"), b"alpha-v2\n", 0),
        (include_bytes!("../fixtures/beta-v1.sh"), b"beta-v1\n", 0),
        (include_bytes!("../fixtures/beta-v2.sh"), b"beta-v2\n", 0),
        (include_bytes!("../fixtures/installer-ok.sh"), b"", 0),
        (include_bytes!("../fixtures/installer-exit-23.sh"), b"", 23),
    ];
    for (source, stdout, code) in cases {
        if bytes == *source {
            io::stdout().write_all(stdout).unwrap();
            io::stdout().flush().unwrap();
            process::exit(*code);
        }
    }
    eprintln!("unknown distribution asset fixture bytes");
    process::exit(93);
}

#[cfg(not(verus_keep_ghost))]
fn published_request(args: &[String], directory: &Path) {
    let (action, bytes) = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [
            "api",
            "--hostname",
            "github.com",
            "repos/example/project/releases/tags/v1",
        ] => ("metadata", fs::read(directory.join("metadata")).unwrap()),
        [
            "api",
            "--hostname",
            "github.com",
            "--paginate",
            "--slurp",
            "repos/example/project/releases/123/assets?per_page=100",
        ] => ("assets", fs::read(directory.join("assets")).unwrap()),
        [
            "api",
            "--hostname",
            "github.com",
            "-H",
            "Accept: application/octet-stream",
            "--allow-escape-sequences",
            "repos/example/project/releases/assets/456",
        ] => ("download", fs::read(directory.join("payload")).unwrap()),
        ["verify-contents", "expected manifest", staged] => {
            assert_ne!(Path::new(staged), directory.join("destination"));
            assert_eq!(
                fs::read(staged).unwrap(),
                fs::read(directory.join("payload")).unwrap()
            );
            ("verify", vec![])
        }
        _ => panic!("unexpected published asset request: {args:?}"),
    };
    writeln!(
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(directory.join("calls"))
            .unwrap(),
        "{action}"
    )
    .unwrap();
    io::stdout().write_all(&bytes).unwrap();
    if env::var("CHRONO_FIXTURE_FAIL").as_deref() == Ok(action) {
        process::exit(17);
    }
}

#[cfg(not(verus_keep_ghost))]
fn fixture_install_command(name: &str, args: &[String], fixture: &Path) {
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(fixture.join("calls"))
        .unwrap();
    let record = if env::var_os("FIXTURE_MISE_PATHS").is_some() {
        use std::os::unix::ffi::OsStringExt;
        let paths = ["MISE_IGNORED_CONFIG_PATHS", "MISE_TRUSTED_CONFIG_PATHS"]
            .map(|key| env::var_os(key).map(|value| value.into_vec()));
        serde_json::to_string(&(name, args, env::current_dir().unwrap(), paths))
    } else {
        serde_json::to_string(&(name, args))
    };
    writeln!(log, "{}", record.unwrap()).unwrap();
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    if env::var("GITHUB_TOKEN").as_deref() == Ok("logged-in-secret") {
        assert_eq!(name, "chrono-host-release");
        assert_eq!(words[1], "--download-pages");
    }
    match (name, words.as_slice()) {
        ("gh", ["auth", "token", "--hostname", "github.com"]) => {
            eprintln!("private-diagnostic");
            match env::var("FIXTURE_LOGIN").as_deref() {
                Ok("yes") => print!("logged-in-secret\r\n"),
                Ok("lf") => println!("logged-in-secret"),
                Ok("raw") => print!("logged-in-secret"),
                Ok("empty") => println!(),
                Ok("extra") => print!("logged-in-secret\n\n"),
                Ok("failed") => {
                    println!("logged-in-secret");
                    process::exit(2);
                }
                Ok("bad") => println!("logged-in-secret\nInjected: value"),
                _ => process::exit(1),
            }
        }
        ("sha256sum", []) | ("shasum", ["-a", "256"]) => {
            use sha2::{Digest, Sha256};
            use std::io::Read;
            let mut input = Vec::new();
            io::stdin().read_to_end(&mut input).unwrap();
            let digest = hex::encode(Sha256::digest(input));
            match env::var("FIXTURE_SUM_FORMAT").as_deref() {
                Ok("tab") => println!("{digest}\t -"),
                Ok("bare") => print!("{digest}\n\n"),
                Ok("failed") => {
                    println!("{digest}  -");
                    eprintln!("read failed");
                    process::exit(17);
                }
                _ => println!("{digest}  -"),
            }
        }
        ("realpath", [path]) => {
            assert_eq!(Path::new(path), fixture.join("mise"));
            println!("{}\n", fixture.join("actual\nmise\r").display());
            if env::var_os("FIXTURE_REALPATH_FAIL").is_some() {
                eprintln!("realpath failed after output");
                process::exit(19);
            }
        }
        ("grep", ["-Fqx", table, path]) => {
            assert_eq!(Path::new(path), fixture.join("CI fixed.toml"));
            assert!(table.starts_with("[tools.\"http:") && table.ends_with("\"]"));
            if !fs::read_to_string(path)
                .unwrap()
                .lines()
                .any(|line| line == *table)
            {
                process::exit(1);
            }
        }
        ("cat", [path]) => {
            let contents = fs::read(path).unwrap();
            if Path::new(path).ends_with("mise.path")
                && env::var_os("FIXTURE_REGISTRY_PATH").is_some()
            {
                assert_eq!(
                    contents,
                    fixture
                        .join("actual\nmise\r")
                        .as_os_str()
                        .as_encoded_bytes()
                );
                if env::var_os("FIXTURE_READ_FAIL").is_some() {
                    eprintln!("cannot read recorded path");
                    process::exit(17);
                }
            }
            io::stdout().write_all(&contents).unwrap();
            if env::var_os("FIXTURE_CAT_LF").is_some() {
                print!("\n\n");
            }
        }
        ("uname", ["-s"]) => print!(
            "{}",
            env::var("FIXTURE_UNAME_S").unwrap_or_else(|_| if cfg!(target_os = "macos") {
                "Darwin"
            } else {
                "Linux"
            }
            .into())
        ),
        ("uname", ["-m"]) => print!(
            "{}",
            env::var("FIXTURE_UNAME_M").unwrap_or_else(|_| if cfg!(target_os = "macos") {
                "arm64"
            } else {
                "x86_64"
            }
            .into())
        ),
        ("mktemp", ["-d", template]) => {
            if env::var_os("FIXTURE_MKTEMP_ERROR").is_some() {
                eprintln!("mktemp fixture failure");
                process::exit(12);
            }
            let template = Path::new(template);
            let prefix = template
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .strip_suffix("XXXXXXXX")
                .unwrap();
            let dir = tempfile::Builder::new()
                .prefix(prefix)
                .tempdir_in(template.parent().unwrap())
                .unwrap()
                .keep();
            println!("{}", dir.display());
        }
        ("rm", ["-f", path]) => {
            if let Some(target) = env::var_os("FIXTURE_FAIL_REMOVE") {
                if Path::new(path).file_name() == Some(target.as_os_str()) {
                    eprintln!("selection removal failed");
                    process::exit(24);
                }
            }
            if let Err(e) = fs::remove_file(path) {
                assert_eq!(e.kind(), io::ErrorKind::NotFound);
            }
        }
        ("rm", ["-rf", "--", path]) => {
            let p = Path::new(path);
            assert!(
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .contains("chrono-install.")
            );
            let work = p.file_name().unwrap().to_string_lossy().starts_with('.');
            let kind = if work { "work" } else { "downloads" };
            if env::var("FIXTURE_CLEANUP_FAIL").as_deref() == Ok(kind) {
                eprintln!("cannot remove {kind}");
                process::exit(if work { 25 } else { 26 });
            }
            fs::remove_dir_all(p).unwrap();
        }
        ("mkdir", ["-p", path]) => fs::create_dir_all(path).unwrap(),
        ("mkdir", [path]) => fs::create_dir(path).unwrap(),
        ("chmod", ["700", path]) => {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        ("mv", ["-f", from, dir]) => {
            let file = Path::new(from).file_name().unwrap();
            if file == "versions.toml" && env::var_os("FIXTURE_FAIL_PUBLISH").is_some() {
                eprintln!("receipt publication failed");
                process::exit(23);
            }
            fs::rename(from, Path::new(dir).join(file)).unwrap();
        }
        ("ln", ["-sfn", from, to]) => {
            if env::var("FIXTURE_LINK_FAIL").as_deref() == Ok(*to) {
                eprintln!("cannot link {to}");
                process::exit(29);
            }
            let to = Path::new(to);
            if to.symlink_metadata().is_ok() {
                fs::remove_file(to).unwrap();
            }
            std::os::unix::fs::symlink(from, to).unwrap();
        }
        ("mise", ["settings", "get", "disable_tools"]) => {
            if let Ok(value) = env::var("FIXTURE_INTERRUPT_INSTALL") {
                let signal = match value.as_str() {
                    "HUP" => libc::SIGHUP,
                    "INT" => libc::SIGINT,
                    "TERM" => libc::SIGTERM,
                    _ => panic!("unexpected fixture signal"),
                };
                // The fixture is the direct child that the installer is waiting for.
                unsafe {
                    assert_eq!(libc::kill(libc::getppid(), signal), 0);
                }
            }
            println!(
                "{}",
                env::var("FIXTURE_DISABLED").unwrap_or_else(|_| "[]".into())
            );
        }
        (
            "jq",
            [
                "-er",
                "--arg",
                "platform",
                platform,
                query,
                ".chrono-harness/config.json",
            ],
        ) => {
            use sha2::{Digest, Sha256};
            assert!(matches!(*platform, "linux-x86_64" | "macos-aarch64"));
            // The full query argument in Copier's registered checkout.
            assert_eq!(
                hex::encode(Sha256::digest(query.as_bytes())),
                "bc70d7d264f368add9ff8086905372638f2d136f64c3139298873f9f915a2f1b"
            );
            if let Ok(selected) = env::var("FIXTURE_REGISTRY_PATH") {
                println!("{selected}");
            } else {
                eprintln!("fixture selector rejected config");
                process::exit(5);
            }
        }
        (
            "jq",
            [
                "-er",
                r#".tools[].program | select(startswith(".chrono-harness/bin/"))"#,
                path,
            ],
        ) => {
            assert_eq!(*path, "./.chrono-harness/selected file.json");
            let contents = fs::read(path).unwrap();
            if contents.is_empty() {
                process::exit(4);
            }
            if let Ok(data) = serde_json::from_slice::<serde_json::Value>(&contents) {
                for tool in data["tools"].as_array().unwrap() {
                    let program = tool["program"].as_str().unwrap();
                    if program.starts_with(".chrono-harness/bin/") {
                        println!("{program}");
                    }
                }
                println!();
                return;
            }
            eprintln!("fixture could not read programs");
            process::exit(23);
        }
        ("jq", ["-c", "input_line_number, .tools", path]) => {
            if env::var_os("FIXTURE_JQ_READ_ERROR").is_some() {
                eprintln!("jq: error: Could not open file {path}: No such file or directory");
                process::exit(2);
            }
            let source = fs::read_to_string(path).unwrap();
            let data: serde_json::Value = serde_json::from_str(&source).unwrap();
            println!("{}\n{}", source.trim_end().lines().count(), data["tools"]);
        }
        ("mise", ["config", "get", "--file", source, field]) => {
            if env::var_os("FIXTURE_CONFIG_ERROR").is_some()
                || env::var("FIXTURE_FAIL_FIELD").as_deref() == Ok(*field)
            {
                eprintln!("config read failed");
                process::exit(13);
            }
            let fields: Vec<_> = field.split('"').collect();
            assert_eq!(fields[0], "tools.");
            let contents = fs::read_to_string(source).unwrap();
            let table = format!("[tools.\"{}\"]", fields[1]);
            let recipe = contents.split_once(&table).unwrap().1;
            let key = match fields[2] {
                ".version" => "version=",
                ".platforms.linux-x64.checksum" => "linux-x64={checksum=",
                ".platforms.macos-arm64.checksum" => "macos-arm64={checksum=",
                other => panic!("unexpected requested field {other}"),
            };
            let line = recipe
                .lines()
                .take_while(|line| !line.ends_with("\"]"))
                .find_map(|line| line.strip_prefix(key))
                .unwrap();
            println!("{}", line.split('"').nth(1).unwrap());
        }
        (
            "curl",
            [
                "--disable",
                "--proto",
                "=https",
                "--fail",
                "--silent",
                "--show-error",
                rest @ ..,
            ],
        ) => {
            use std::io::Read;
            let mut input = Vec::new();
            io::stdin().read_to_end(&mut input).unwrap();
            let expected = env::var("FIXTURE_EXPECT_TOKEN").ok();
            assert!(env::var_os("GITHUB_TOKEN").is_none() && env::var_os("GH_TOKEN").is_none());
            if let Some(token) = &expected {
                assert_eq!(&rest[..2], ["-H", "@-"]);
                assert_eq!(input, format!("Authorization: Bearer {token}\n").as_bytes());
            }
            let rest = match rest {
                ["-H", "@-", rest @ ..] => {
                    assert!(
                        expected.is_some() || input == b"Authorization: Bearer fixture-token\n"
                    );
                    rest
                }
                rest => {
                    assert_eq!(input, b"\n");
                    rest
                }
            };
            let ["-D", headers, "-o", body, url] = rest else {
                panic!("unexpected page request {rest:?}")
            };
            let (repository, page) = url
                .strip_prefix("https://api.github.com/repos/")
                .unwrap()
                .split_once("/releases?per_page=100&page=")
                .unwrap();
            assert!(matches!(repository, "example/project" | "other/project"));
            let page: usize = page.parse().unwrap();
            assert!((1..=2).contains(&page));
            assert_eq!(
                Path::new(headers).file_name().unwrap().to_str().unwrap(),
                format!("{page:020}.headers")
            );
            assert_eq!(
                Path::new(body).file_name().unwrap().to_str().unwrap(),
                format!("{page:020}.json")
            );
            if env::var_os("FIXTURE_API_ERROR").is_some()
                || (repository == "other/project" && env::var_os("FIXTURE_OTHER_FAIL").is_some())
                || (page == 2 && env::var("FIXTURE_SECOND_PAGE").as_deref() == Ok("fetch"))
            {
                if let Ok(response) = env::var("FIXTURE_RESPONSE") {
                    fs::write(headers, response).unwrap();
                }
                eprintln!("curl fixture failed");
                process::exit(22);
            }
            fs::write(headers, if page == 1 { "next" } else { "done" }).unwrap();
            fs::write(body, serde_json::to_vec(&[repository]).unwrap()).unwrap();
        }
        ("chrono-host-release", ["resolve-install-v1", "--page-state", headers]) => {
            if Path::new(headers).ends_with("00000000000000000002.headers") {
                match env::var("FIXTURE_SECOND_PAGE").as_deref() {
                    Ok("resolve") => {
                        println!("done");
                        eprintln!("page resolver failed");
                        process::exit(17);
                    }
                    Ok("invalid") => {
                        println!("next ");
                        return;
                    }
                    _ => (),
                }
            }
            if let Ok(state) = env::var("FIXTURE_PAGE_STATE") {
                println!("{state}");
            } else {
                println!("{}", fs::read_to_string(headers).unwrap());
            }
        }
        ("mise", ["ls", "--current", "--json", "http:sample"]) => {
            assert_eq!(env::current_dir().unwrap(), fixture);
            io::stdout()
                .write_all(&fs::read(fixture.join("selection")).unwrap())
                .unwrap();
        }
        ("mise", ["install"]) => {
            assert_eq!(env::current_dir().unwrap(), fixture);
        }
        ("mise", ["install", "http:sample"]) => {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(env::current_dir().unwrap(), fixture);
            let directory = fixture.join("installs/http-sample/2.0");
            fs::create_dir_all(&directory).unwrap();
            let target = directory.join("sample");
            // A cache hit leaves the existing bytes and permissions untouched.
            if !target.exists() {
                fs::write(&target, b"release").unwrap();
                fs::set_permissions(target, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        ("mise", ["which", "sample"]) => {
            assert_eq!(env::current_dir().unwrap(), fixture);
            let link = fixture.join("install-link");
            if link.is_symlink() {
                assert_eq!(fs::read_link(&link).unwrap(), Path::new("installs"));
                fs::remove_file(&link).unwrap();
                std::os::unix::fs::symlink("moved", &link).unwrap();
            }
            let outside = fixture.join("outside");
            let selected = if outside.exists() {
                outside
            } else {
                fixture.join("installs/http-sample/2.0/sample")
            };
            println!("{}", selected.display());
        }
        ("mise", ["-C", temp, "install", tools @ ..]) => {
            assert!(Path::new(temp).join("mise.toml").is_file());
            for tool in tools {
                assert!(
                    matches!(tool.split_once('@'), Some(("http:fixture" | "http:profile" | "http:a.b" | "http:_chrono_pins_sha256" | "http:_chrono_request_sha256", version)) if !version.is_empty())
                );
            }
            if env::var_os("CHRONO_FAIL_MISE").is_some() {
                eprintln!("fixture install failed");
                process::exit(9);
            }
            if let Some(input) = env::var_os("CHRONO_CHANGE_MISE_INPUT") {
                fs::write(input, b"changed during installation").unwrap();
            }
        }
        ("mise", ["-C", _, "which", command]) => {
            if let Some(bytes) = env::var_os("FIXTURE_WHICH_OUTPUT") {
                assert_eq!(*command, "fixture");
                io::stdout().write_all(bytes.as_encoded_bytes()).unwrap();
            } else {
                println!("{}", fixture.join(command).display());
            }
        }
        ("mise", ["which", command]) => {
            println!("{}", fixture.join("ambient").join(command).display())
        }
        (
            "curl",
            [
                "--disable",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                url,
                "-o",
                dest,
            ],
        ) => {
            assert!(url.starts_with("https://github.com/chrono-harness/chrono-harness-host-release/releases/download/v1.2.3/chrono-host-release-"));
            assert!(url.contains("?request=chrono-install."));
            if env::var_os("FIXTURE_BAD_SEED").is_some() {
                fs::write(dest, b"unexpected seed bytes").unwrap();
            } else {
                fs::copy(env::current_exe().unwrap(), dest).unwrap();
            }
        }
        (
            "chrono-host-release",
            [
                "resolve-install-v1",
                "--download-pages",
                repository @ ("example/project" | "other/project"),
                pages,
            ],
        ) => {
            if let Ok(token) = env::var("FIXTURE_EXPECT_TOKEN") {
                assert_eq!(env::var("GITHUB_TOKEN").unwrap(), token);
            }
            if env::var_os("FIXTURE_API_ERROR").is_some()
                || (*repository == "other/project" && env::var_os("FIXTURE_OTHER_FAIL").is_some())
            {
                process::exit(22);
            }
            fs::create_dir(pages).unwrap();
            fs::write(
                Path::new(pages).join("000001.json"),
                serde_json::to_vec(&[repository]).unwrap(),
            )
            .unwrap();
        }
        (
            "chrono-host-release",
            [
                "resolve-install-v1",
                "--fresh-mise-tool" | "--mise-tool",
                command,
                repository @ ("example/project" | "other/project"),
                selector,
                linux,
                mac,
                pages @ ..,
            ],
        ) => {
            assert_eq!(*linux, format!("{command}-linux-x86_64"));
            assert_eq!(*mac, format!("{command}-macos-aarch64"));
            for page in pages {
                let source: Vec<String> = serde_json::from_slice(&fs::read(page).unwrap()).unwrap();
                if source != [*repository] {
                    eprintln!("wrong pages for {repository}: {source:?}");
                    process::exit(41);
                }
                assert_eq!(
                    Path::new(page)
                        .parent()
                        .unwrap()
                        .file_name()
                        .unwrap()
                        .to_str()
                        .unwrap(),
                    match *repository {
                        "example/project" => "example@project",
                        "other/project" => "other@project",
                        _ => unreachable!(),
                    }
                );
            }
            match pages {
                [page] => assert_eq!(Path::new(page).file_name().unwrap(), "000001.json"),
                [one, two] => {
                    assert_eq!(
                        Path::new(one).file_name().unwrap(),
                        "00000000000000000001.json"
                    );
                    assert_eq!(
                        Path::new(two).file_name().unwrap(),
                        "00000000000000000002.json"
                    );
                }
                _ => panic!("unexpected resolver inputs: {pages:?}"),
            }
            let version = match *selector {
                "stable" => "2.0.0",
                "preview" => "2.1.0-alpha.1",
                "v2.4.1-rc.2" => "2.4.1-rc.2",
                "v1.2.3" => "1.2.3",
                "v9.9.9" => process::exit(2),
                other => panic!("unregistered selector {other}"),
            };
            let recipe = fs::read_to_string(fixture.join(format!("{command}.toml"))).unwrap();
            print!("{}", recipe.replace("VERSION", version));
        }
        ("sed", [expression, path]) => {
            assert!(Path::new(path).ends_with("release.toml"));
            let suffix = expression
                .strip_prefix(r#"s|", checksum = |?request="#)
                .and_then(|s| s.strip_suffix(r#"", checksum = |"#))
                .unwrap();
            assert!(suffix.starts_with("chrono-install."));
            let raw = fs::read_to_string(path).unwrap();
            if env::var_os("FIXTURE_SED_ERROR").is_some() {
                print!("partial sed output");
                eprintln!("sed fixture failed");
                process::exit(23);
            }
            print!(
                "{}",
                raw.lines()
                    .map(|line| {
                        line.replacen(
                            r#"", checksum = "#,
                            &format!(r#"?request={suffix}", checksum = "#),
                            1,
                        ) + "\n"
                    })
                    .collect::<String>()
            );
        }
        _ => panic!("unexpected install command: {name} {args:?}"),
    }
}
