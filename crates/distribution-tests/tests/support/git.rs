use std::{env, fs, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    // Script changes after the initial tree lookup, before publication's second checks.
    let scenario = fs::read_to_string("scenario").unwrap_or_default();
    let reread = fs::exists("tree-read").unwrap();
    match args.as_slice() {
        ["status", "--porcelain"] if scenario == "status-error" => {
            eprintln!("status unavailable");
            return ExitCode::FAILURE;
        }
        ["status", "--porcelain"] if reread && scenario == "late-dirty" => {
            println!(" M source");
        }
        ["status", "--porcelain"] => match fs::read("source") {
            Ok(bytes) if bytes == b"real input" => (),
            Ok(_) => println!(" M source"),
            Err(_) => return ExitCode::FAILURE,
        },
        ["rev-parse", "HEAD"] if reread && scenario == "late-dirty" => {
            panic!("read HEAD after a dirty status");
        }
        ["rev-parse", "HEAD"] if reread && scenario == "moved" => println!("{}", "c".repeat(40)),
        ["rev-parse", "HEAD"] => println!("{}", "a".repeat(40)),
        ["rev-parse", "HEAD^{tree}"] => {
            if !scenario.is_empty() {
                fs::write("tree-read", b"read").unwrap();
            }
            println!("{}", "b".repeat(40));
        }
        _ => return ExitCode::FAILURE,
    }
    ExitCode::SUCCESS
}
