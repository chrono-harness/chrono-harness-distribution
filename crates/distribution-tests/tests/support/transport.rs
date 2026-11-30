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
fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("bootstrap") {
        process::exit(bootstrap::dispatch(&args[1..]));
    }
    if args.first().map(String::as_str) == Some("asset") {
        return asset(&args[1..]);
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
    if let Ok(code) = env::var("CHRONO_FIXTURE_CURL_FAILURE") {
        process::exit(code.parse().unwrap());
    }
    let source = env::var_os("CHRONO_FIXTURE_RELEASE").unwrap();
    fs::copy(Path::new(&source).join(member), &args[14]).unwrap();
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
