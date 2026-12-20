#![allow(unexpected_cfgs)]
#[cfg(not(verus_keep_ghost))]
use verus_builtin_macros::verus;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

verus! {
/// Rust decodes one OS argument and supplies its original position, including argv[0].
pub fn argument<T, E>(index: usize, decoded: Result<T, E>) -> (out: Result<Option<T>, usize>)
    ensures out == match decoded {
        Err(_) => Err(index),
        Ok(value) => if index == 0 { Ok(None) } else { Ok(Some(value)) },
    },
{
    match decoded {
        Err(_) => Err(index),
        Ok(_) if index == 0 => Ok(None),
        Ok(value) => Ok(Some(value)),
    }
}

/// Special commands consume the command name. Ordinary commands keep the whole argv.
pub fn dispatch<'a,T,F,A,L,M,D>(
    args: &'a [String], fixed: F, action: A, launch: L, mise: M, ordinary: D,
) -> (out: T)
    where F: FnOnce(&'a [String]) -> T, A: FnOnce(&'a [String]) -> T,
        L: FnOnce(&'a [String]) -> T, M: FnOnce(&'a [String]) -> T, D: FnOnce(&'a [String]) -> T,
    requires
        forall|a: &'a [String]| fixed.requires((a,)) && action.requires((a,))
            && launch.requires((a,)) && mise.requires((a,)) && ordinary.requires((a,)),
    ensures
        if args@.len() > 0 && args@[0]@ == "install-fixed-components"@ {
            exists|tail: &'a [String]| tail@ == args@.drop_first() && fixed.ensures((tail,), out)
        }
        else if args@.len() > 0 && args@[0]@ == "install-component-action"@ {
            exists|tail: &'a [String]| tail@ == args@.drop_first() && action.ensures((tail,), out)
        }
        else if args@.len() > 0 && args@[0]@ == "launch-release-v1"@ {
            exists|tail: &'a [String]| tail@ == args@.drop_first() && launch.ensures((tail,), out)
        }
        else if args@.len() > 0 && args@[0]@ == "install-mise"@ {
            exists|tail: &'a [String]| tail@ == args@.drop_first() && mise.ensures((tail,), out)
        }
        else { ordinary.ensures((args,), out) },
{
    if args.len() == 0 { return ordinary(args); }
    let name = args[0].as_str();
    let (_, tail) = args.split_at(1);
    if name == "install-fixed-components" { fixed(tail) }
    else if name == "install-component-action" { action(tail) }
    else if name == "launch-release-v1" { launch(tail) }
    else if name == "install-mise" { mise(tail) }
    else { ordinary(args) }
}

pub enum OutputStep<R, E> { Write(R, Result<(), E>), Flush(Result<(), E>) }

pub trait ReportOutput<R, E> {
    spec fn steps(&self) -> Seq<OutputStep<R, E>>;
    fn write(&mut self, report: R) -> (r: Result<(), E>)
        ensures final(self).steps() == old(self).steps().push(OutputStep::<R, E>::Write(report, r));
    fn flush(&mut self) -> (r: Result<(), E>)
        ensures final(self).steps() == old(self).steps().push(OutputStep::<R, E>::Flush(r));
}

/// A business failure skips stdout. A write failure skips flush. Each error keeps its origin.
pub fn publish<R, E, W: ReportOutput<R, E>>(command: Result<R, E>, output: &mut W)
    -> (result: Result<(), E>)
    ensures match command {
        Err(error) => final(output).steps() == old(output).steps() && result == Result::<(), E>::Err(error),
        Ok(report) => {
            let before = old(output).steps();
            ||| (result.is_err() && final(output).steps() == before.push(OutputStep::<R,E>::Write(report, result)))
            ||| final(output).steps() == before.push(OutputStep::<R,E>::Write(report, Ok(())))
                                        .push(OutputStep::<R,E>::Flush(result))
        },
    },
{
    let report = command?;
    output.write(report)?;
    output.flush()
}

pub enum Failure<E> { Argument(usize), Distribution(E), Install(u8, Option<E>) }

pub fn terminal<E>(result: Result<(), Failure<E>>) -> (out: (u8, Option<Failure<E>>))
    ensures out == match result {
        Ok(()) => (0u8, None),
        Err(Failure::Argument(index)) => (2u8, Some(Failure::Argument(index))),
        Err(Failure::Distribution(error)) => (1u8, Some(Failure::Distribution(error))),
        Err(Failure::Install(code, error)) => (code, Some(Failure::Install(code, error))),
    },
{
    match result {
        Ok(()) => (0, None),
        Err(error @ Failure::Argument(_)) => (2, Some(error)),
        Err(error @ Failure::Distribution(_)) => (1, Some(error)),
        Err(error @ Failure::Install(code,_)) => (code, Some(error)),
    }
}
}

#[cfg(not(verus_keep_ghost))]
mod native {
    use super::{Failure, ReportOutput, argument, publish};
    use serde_json::Value;
    use std::io::{self, Write};

    impl ReportOutput<Value, String> for io::StdoutLock<'_> {
        // verus-boundary 52562ae1fe9fe70406c070e98805590f3cd02f2ec4a05c4143995eb5d5ae2284 Serialize the report into the locked OS stdout stream and surface its write error.
        fn write(&mut self, report: Value) -> Result<(), String> {
            writeln!(self, "{report}").map_err(|e| e.to_string())
        }
        // verus-boundary ec8ccef06cfb907896f18b6721e0deb78425bac471e1b3cf4144920d7db08e2f Flush the same stdout lock and translate the operating system error to text.
        fn flush(&mut self) -> Result<(), String> {
            Write::flush(self).map_err(|e| e.to_string())
        }
    }

    // Assembly reads this declaration from the verified platform executable.
    #[used]
    #[cfg_attr(target_os = "macos", unsafe(link_section = "__TEXT,__chrono_launch"))]
    #[cfg_attr(target_os = "linux", unsafe(link_section = ".chrono_launch"))]
    static RELEASE_COMMAND: [u8; 17] = *b"launch-release-v1";

    // verus-boundary 581ed1b6407336f0f76a10b0b75e6c706a16c6b5670cf706ea8a7019b69fb84b Decode argv and bind dispatch to the four installation interfaces and ordinary JSON output. argument and publish govern decoding and stdout errors.
    pub(super) fn run() -> Result<(), Failure<String>> {
        let args = std::env::args_os()
            .enumerate()
            .filter_map(|(index, raw)| argument(index, raw.into_string()).transpose())
            .collect::<Result<Vec<_>, _>>()
            .map_err(Failure::Argument)?;
        let install =
            |e: chrono_distribution::mise_install::Failure| Failure::Install(e.status, e.message);
        super::dispatch(
            &args,
            |tail| chrono_distribution::mise_install::run_fixed_components(tail).map_err(install),
            |tail| chrono_distribution::mise_install::run_action(tail).map_err(install),
            |tail| {
                chrono_distribution::launch_release(tail, |report| {
                    publish(Ok(report), &mut io::stdout().lock())
                })
                .map_err(|(code, message)| Failure::Install(code, message))
            },
            |tail| chrono_distribution::mise_install::run(tail).map_err(install),
            |words| {
                publish(chrono_distribution::run(words), &mut io::stdout().lock())
                    .map_err(Failure::Distribution)
            },
        )
    }
}

#[cfg(not(verus_keep_ghost))]
// verus-boundary 5d305f6abaff3fbc477bd6412cf2187d42a0dd6e7d93f47fef9d7e96d55db3b0 Print the diagnostic supplied by terminal to stderr and convert its exact status to the OS exit type.
fn main() -> std::process::ExitCode {
    let (code, failure) = terminal(native::run());
    match failure {
        Some(Failure::Argument(index)) => {
            eprintln!("E_USAGE: argument at argv index {index} must be valid UTF-8")
        }
        Some(Failure::Distribution(error)) => eprintln!("E_DISTRIBUTION: {error}"),
        Some(Failure::Install(_, Some(error))) => eprintln!("{error}"),
        Some(Failure::Install(_, None)) | None => {}
    }
    code.into()
}
