//! Release acceptance for chrono-distribution.
#![allow(unexpected_cfgs)]
#[cfg(not(verus_keep_ghost))]
use verus_builtin_macros::verus;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

verus! {
fn version_end(tag:&[u8])->(end:usize)
    ensures end<=tag.len(), end<tag.len() ==> tag@[end as int]==45,
        forall |j:int| 0<=j<end ==> tag@[j]!=45,
{
    let mut i=0;
    while i < tag.len()
        invariant i<=tag.len(), forall |j:int| 0<=j<i ==> tag@[j]!=45,
        decreases tag.len()-i,
    {
        if tag[i]==45 {return i;}
        i+=1;
    }
    i
}
fn matches(code:i32,reported:&String,expected:&String)->(ok:bool)
    ensures ok == (code==0 && reported@ == expected@),
{ code==0 && *reported==*expected }
}

#[cfg(not(verus_keep_ghost))]
mod native {
    use super::*;
    use std::{
        env, fs,
        io::Write,
        path::{Path, PathBuf},
        process::Command,
    };
    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
    type Run<'a> = dyn FnMut(&mut Command) -> Result<(i32, Vec<u8>, Vec<u8>)> + 'a;

    fn exercise(binary: &Path, tag: &str, run: &mut Run<'_>) -> Result<()> {
        let tag = tag.strip_prefix('v').unwrap_or(tag);
        let expected = format!(
            "\"chrono-distribution {}\"",
            &tag[..version_end(tag.as_bytes())]
        );
        let (code, out, err) = run(Command::new(binary).arg("--version"))?;
        std::io::stderr().write_all(&err)?;
        let reported = std::str::from_utf8(&out)?.trim_end_matches('\n').to_owned();
        if !matches(code, &reported, &expected) {
            return Err(format!("expected {expected}, got {reported} with exit {code}").into());
        }
        Ok(())
    }

    pub fn build() -> Result<()> {
        if !env::args().skip(1).eq(["--build"]) {
            return Err("expected --build".into());
        }
        let temp = PathBuf::from(env::var("RUNNER_TEMP")?);
        let binary =
            PathBuf::from(env::var("CARGO_TARGET_DIR")?).join("release/chrono-distribution");
        exercise(&binary, &env::var("GITHUB_REF_NAME")?, &mut |cmd| {
            let out = cmd.output()?;
            Ok((
                out.status.code().ok_or("child terminated by signal")?,
                out.stdout,
                out.stderr,
            ))
        })?;
        let dist = temp.join("dist");
        fs::create_dir(&dist)?;
        fs::copy(
            binary,
            dist.join(format!("chrono-distribution-{}", env::var("PLATFORM")?)),
        )?;
        Ok(())
    }

    #[test]
    fn version_preserves_quotes_and_only_removes_the_prerelease_suffix() {
        for (tag, actual, code, ok) in [
            (
                "v1.2.3-pre-more",
                "\"chrono-distribution 1.2.3\"\n",
                0,
                true,
            ),
            ("1.2.3", "\"chrono-distribution 1.2.3\"", 0, true),
            ("v1.2.3", "chrono-distribution 1.2.3", 0, false),
            ("v1.2.3", "\"chrono-distribution 1.2.3\"\r\n", 0, false),
            ("v1.2.3", "\"chrono-distribution 1.2.3\"", 1, false),
        ] {
            let result = exercise(Path::new("/program"), tag, &mut |cmd| {
                assert_eq!(cmd.get_program(), "/program");
                assert_eq!(cmd.get_args().collect::<Vec<_>>(), ["--version"]);
                Ok((code, actual.as_bytes().to_vec(), vec![]))
            });
            assert_eq!(result.is_ok(), ok);
        }
    }
}

#[cfg(not(verus_keep_ghost))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    native::build()
}
