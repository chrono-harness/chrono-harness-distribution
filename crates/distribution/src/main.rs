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
        fn write(&mut self, report: Value) -> Result<(), String> {
            writeln!(self, "{report}").map_err(|e| e.to_string())
        }
        fn flush(&mut self) -> Result<(), String> {
            Write::flush(self).map_err(|e| e.to_string())
        }
    }

    // Assembly reads this declaration from the verified platform executable.
    #[used]
    #[cfg_attr(target_os = "macos", unsafe(link_section = "__TEXT,__chrono_launch"))]
    #[cfg_attr(target_os = "linux", unsafe(link_section = ".chrono_launch"))]
    static RELEASE_COMMAND: [u8; 17] = *b"launch-release-v1";

    pub(super) fn run() -> Result<(), Failure<String>> {
        let mut args = Vec::new();
        for (index, raw) in std::env::args_os().enumerate() {
            if let Some(text) = argument(index, raw.into_string()).map_err(Failure::Argument)? {
                args.push(text);
            }
        }
        if args
            .first()
            .is_some_and(|op| op == "install-fixed-components")
        {
            return chrono_distribution::mise_install::run_fixed_components(&args[1..])
                .map_err(|e| Failure::Install(e.status, e.message));
        }
        if args
            .first()
            .is_some_and(|operation| operation == "install-component-action")
        {
            return chrono_distribution::mise_install::run_action(&args[1..])
                .map_err(|e| Failure::Install(e.status, e.message));
        }
        if args
            .first()
            .is_some_and(|op| op.as_bytes() == &RELEASE_COMMAND)
        {
            return chrono_distribution::launch_release(&args[1..], |report| {
                publish(Ok(report), &mut io::stdout().lock())
            })
            .map_err(|(code, message)| Failure::Install(code, message));
        }
        if args
            .first()
            .is_some_and(|operation| operation == "install-mise")
        {
            return chrono_distribution::mise_install::run(&args[1..])
                .map_err(|e| Failure::Install(e.status, e.message));
        }
        publish(chrono_distribution::run(&args), &mut io::stdout().lock())
            .map_err(Failure::Distribution)
    }
}

#[cfg(not(verus_keep_ghost))]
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
