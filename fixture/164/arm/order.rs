use std::{env, fs, path::Path, process::Command};
fn main() {
    assert_eq!(env::consts::ARCH, "aarch64");
    assert_eq!(env::consts::OS, "linux");
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [original, candidate, caller, mode] = args.as_slice() else {
        panic!("original candidate empty-caller observe|require")
    };
    let caller = Path::new(caller);
    fs::create_dir(caller).unwrap();
    for cwd in ["foreign", "inside"] {
        for value in [
            None,
            Some(""),
            Some("invalid!"),
            Some("nightly"),
            Some("stable"),
            Some("preview"),
            Some("v1.2.3-alpha.2"),
        ] {
            let mut observed = Vec::new();
            for owner in [original, candidate] {
                let entry = Path::new(owner)
                    .canonicalize()
                    .unwrap()
                    .join(".chrono-harness/install-tools.sh");
                let mut c = Command::new("/bin/sh");
                c.current_dir(if cwd == "foreign" {
                    caller
                } else {
                    Path::new(owner)
                })
                .arg(if cwd == "foreign" {
                    entry
                } else {
                    ".chrono-harness/install-tools.sh".into()
                })
                .env_remove("CHRONO_TOOL_CHANNEL");
                if let Some(v) = value {
                    c.env("CHRONO_TOOL_CHANNEL", v);
                }
                let o = c.output().unwrap();
                assert!(o.stdout.is_empty());
                assert_eq!(o.status.code(), Some(1));
                observed.push(String::from_utf8(o.stderr).unwrap());
            }
            let expected = match value {
                Some("" | "invalid!") => "Invalid CHRONO_TOOL_CHANNEL.\n",
                Some("nightly") => {
                    "CHRONO_TOOL_CHANNEL expects stable, preview or an exact v tag.\n"
                }
                _ => "Unsupported installation platform.\n",
            };
            assert_eq!(observed[0], expected);
            println!(
                "{cwd} {value:?}: old={:?}; candidate={:?}",
                observed[0].trim_end(),
                observed[1].trim_end()
            );
            if mode == "require" {
                assert_eq!(observed[0], observed[1]);
            }
            assert_eq!(fs::read_dir(caller).unwrap().count(), 0);
        }
    }
}
