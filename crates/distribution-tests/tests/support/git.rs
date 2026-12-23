#![allow(unexpected_cfgs)]
#[cfg(not(verus_keep_ghost))]
use verus_builtin_macros::verus;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

verus! {
pub enum Change { None, Unavailable, Dirty, Moved }

/// Late changes become visible only after packaging has read the tree.
pub fn observed(scenario: &str, read_tree: bool) -> (change: Change)
    ensures
        (change is Unavailable) == (scenario@ == "status-error"@),
        (change is Dirty) == (read_tree && scenario@ == "late-dirty"@),
        (change is Moved) == (read_tree && scenario@ == "moved"@),
{
    if scenario == "status-error" { Change::Unavailable }
    else if read_tree && scenario == "late-dirty" { Change::Dirty }
    else if read_tree && scenario == "moved" { Change::Moved }
    else { Change::None }
}
}

#[cfg(not(verus_keep_ghost))]
use std::{env, fs, process::ExitCode};

#[cfg(not(verus_keep_ghost))]
fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let scenario = fs::read_to_string("scenario").unwrap_or_default();
    let change = observed(&scenario, fs::exists("tree-read").unwrap());
    match args.as_slice() {
        ["status", "--porcelain"] if matches!(change, Change::Unavailable) => {
            eprintln!("status unavailable");
            return ExitCode::FAILURE;
        }
        ["status", "--porcelain"] if matches!(change, Change::Dirty) => {
            println!(" M source");
        }
        ["status", "--porcelain"] => match fs::read("source") {
            Ok(bytes) if bytes == b"real input" => (),
            Ok(_) => println!(" M source"),
            Err(_) => return ExitCode::FAILURE,
        },
        ["rev-parse", "HEAD"] if matches!(change, Change::Dirty) => {
            panic!("read HEAD after a dirty status");
        }
        ["rev-parse", "HEAD"] if matches!(change, Change::Moved) => println!("{}", "c".repeat(40)),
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
