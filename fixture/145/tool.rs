use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{self, Command},
};
fn main() {
    let mut args = env::args();
    let invoked = args.next().unwrap();
    let name = Path::new(&invoked).file_name().unwrap().to_str().unwrap();
    let args: Vec<_> = args.collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let root = env::current_dir().unwrap();
    let mut trace = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(root.join("trace"))
        .unwrap();
    writeln!(trace, "{name} {args:?}").unwrap();
    if env::var("REPLAY_FAIL").as_deref() == Ok(name) {
        eprintln!("fixture {name} failure");
        process::exit(17);
    }
    match (name, &words[..]) {
        ("mise", ["settings", "get", "disable_tools"]) => {
            print!("{}", fs::read_to_string(root.join("disabled")).unwrap())
        }
        ("mise", ["config", "get", "--file", _, field]) => {
            if env::var("REPLAY_FAIL").as_deref() == Ok("config") {
                eprintln!("fixture config failed: {field}");
                process::exit(17);
            }
            if field.ends_with(".version") {
                println!("1.2.3")
            } else {
                assert!(field.ends_with(".checksum"));
                println!("sha256:{}", env::var("REPLAY_DIGEST").unwrap())
            }
        }
        ("mise", ["-C", _, "install", ..]) => {
            if env::var("REPLAY_FAIL").as_deref() == Ok("install") {
                eprintln!("fixture install failed");
                process::exit(17);
            }
        }
        ("mise", ["-C", _, "which", tool]) | ("mise", ["which", tool]) => {
            println!("{}", root.join("installed").join(tool).display())
        }
        ("mktemp", ["-d", template]) => {
            let path =
                PathBuf::from(template.strip_suffix("XXXXXXXX").unwrap().to_string() + "tE5t1234");
            fs::create_dir(&path).unwrap();
            println!("{}", path.display());
        }
        ("curl", _) if args.get(args.len() - 2).map(String::as_str) == Some("-o") => {
            fs::copy(env::current_exe().unwrap(), &args[args.len() - 1]).unwrap();
        }
        ("curl", _) => {
            let h = args.iter().position(|v| v == "-D").unwrap();
            let o = args.iter().position(|v| v == "-o").unwrap();
            fs::write(&args[h + 1], "fixture headers").unwrap();
            fs::write(&args[o + 1], "[]").unwrap();
            let mut data = Vec::new();
            io::stdin().read_to_end(&mut data).unwrap();
            assert_eq!(data, b"\n");
        }
        ("chrono-host-release", ["resolve-install-v1", "--download-pages", _, directory]) => {
            if env::var("REPLAY_FAIL").as_deref() == Ok("download-pages") {
                eprintln!("recorded download-pages failure");
                process::exit(41);
            }
            let directory = Path::new(directory);
            fs::create_dir(directory).unwrap();
            fs::write(directory.join("00000000000000000001.json"), b"[]").unwrap();
        }
        ("chrono-host-release", ["resolve-install-v1", "--page-state", _]) => println!("done"),
        ("chrono-host-release", ["resolve-install-v1", "--fresh-mise-tool", cmd, ..]) => {
            println!("[tools.\"http:{cmd}\"]\nversion=\"1.2.3\"")
        }
        ("sha256sum", []) | ("shasum", ["-a", "256"]) => {
            let mut data = Vec::new();
            io::stdin().read_to_end(&mut data).unwrap();
            if data.starts_with(b"fixture binary") {
                println!("{}  -", env::var("REPLAY_DIGEST").unwrap())
            } else {
                println!("{}  -", env::var("REPLAY_SEED_DIGEST").unwrap());
            }
        }
        _ => {
            let exe = [Path::new("/usr/bin"), Path::new("/bin")]
                .iter()
                .map(|p| p.join(name))
                .find(|p| p.is_file())
                .unwrap();
            let err = Command::new(exe).args(&args).exec();
            panic!("{err}");
        }
    }
}
