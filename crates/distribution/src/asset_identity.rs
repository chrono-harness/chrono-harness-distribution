//! Admission of release member names and the lowercase hexadecimal identities used by the manifest.
#![allow(unexpected_cfgs)]
#[cfg(not(verus_keep_ghost))]
use verus_builtin_macros::verus;
#[cfg(verus_keep_ghost)]
use vstd::{prelude::*, std_specs::cmp::OrdSpec, string::StringSliceAdditionalSpecFns};

#[cfg(verus_keep_ghost)]
#[path = "main.rs"]
pub mod cli;

#[cfg(verus_keep_ghost)]
#[path = "mise_install.rs"]
pub mod mise_install;

#[cfg(verus_keep_ghost)]
#[path = "staging.rs"]
mod staging;
#[cfg(not(verus_keep_ghost))]
use crate::mise_install;
#[cfg(not(verus_keep_ghost))]
use crate::staging;
pub use staging::{
    InstallPublication, compare_adoption, publish_install, removable_stage_member, reuse_payload,
    same_adoption_contents, stage_file, stage_name, valid_stage_id,
};

#[cfg(verus_keep_ghost)]
#[path = "lib.rs"]
mod release;
#[cfg(not(verus_keep_ghost))]
pub use crate::valid_release_header;
#[cfg(verus_keep_ghost)]
pub use release::valid_release_header;

#[cfg(verus_keep_ghost)]
pub use staging::append_error;

// Marker cleanup and rollback share the same conditional unlink operation.
pub use self::unlink_if as clear_marker;

verus! {
/// Git and the filesystem provide the actual observations. A clean source is required
/// both before reading assets and before publishing their fixed commit.
pub fn clean_source(status: &str) -> (clean: bool)
    ensures clean == (status@.len() == 0),
{ status.is_empty() }

pub fn same_text(a: &str, b: &str) -> (same: bool)
    ensures same == (a@ == b@),
{
    proof {
        vstd::utf8::encode_utf8_decode_utf8(a@);
        vstd::utf8::encode_utf8_decode_utf8(b@);
    }
    same_adoption_contents(a.as_bytes(), b.as_bytes())
}

pub fn pack_plan(schema: &str, assets: usize) -> (ok: bool)
    ensures ok == (schema@ == "chrono-release-plan/v1"@ && assets > 0),
{ same_text(schema, "chrono-release-plan/v1") && assets > 0 }

/// Admit the install lock header before checking each installer and its destination.
pub fn install_declaration(schema: &str, members: usize, installers: usize) -> (ok: bool)
    ensures ok == (schema@ == "chrono-install/v1"@ && members > 0 && installers > 0),
{ same_text(schema, "chrono-install/v1") && members > 0 && installers > 0 }

pub fn absent_output(inputs: usize, exists: bool) -> (ok: bool)
    ensures ok == (inputs > 0 && !exists),
{ inputs > 0 && !exists }

pub fn available_asset(file: &str, expected: &str, first: bool) -> (ok: bool)
    ensures ok == (file@ == expected@ && first),
{ same_text(file, expected) && first }

pub fn directory_source(absolute: bool, directory: bool) -> (ok: bool)
    ensures ok == (absolute && directory),
{ absolute && directory }

/// The standard library decodes the literal HTTPS prefix; inspect the entire remaining
/// original byte slice, including authority and path, for the excluded delimiters.
pub fn https_source(suffix: Option<&[u8]>, curl: &str) -> (ok: bool)
    ensures ok == (curl@.len() > 0 && suffix.is_some() && suffix.unwrap().len() > 0
        && forall|i:int| 0 <= i < suffix.unwrap().len() ==> {
            let b = #[trigger] suffix.unwrap()@[i];
            b != 63 && b != 35 && b != 10 && b != 13 && b != 64
        }),
{
    let Some(bytes) = suffix else { return false; };
    if bytes.is_empty() || curl.is_empty() { return false; }
    let mut i = 0;
    while i < bytes.len()
        invariant i <= bytes.len(), suffix == Some(bytes), curl@.len() > 0, bytes.len() > 0,
            forall|j:int| 0 <= j < i ==> {
                let b = #[trigger] bytes@[j]; b != 63 && b != 35 && b != 10 && b != 13 && b != 64
            },
        decreases bytes.len() - i,
    {
        let b = bytes[i];
        if b == 63 || b == 35 || b == 10 || b == 13 || b == 64 {
            assert(suffix.unwrap()@[i as int] == b);
            return false;
        }
        i += 1;
    }
    true
}

pub const LAUNCHER_TEMPLATE: &'static str = include_str!("../../../assets/distribution/bootstrap.sh");

/// Emit this body only where the published legacy invocation must be preserved.
pub const LEGACY_LAUNCHER_COMMANDS: &'static str = r##"adopt_manifest() {
    fetch release.json "$bootstrap_tmp/release.json"
    verify "$bootstrap_tmp/release.json" "$manifest_sha256" "$manifest_size"
    set -- "$installer" adopt --host-root "$host_root" --manifest "$bootstrap_tmp/release.json"
@ADOPT_SOURCE@
    case "$replace:${tools:+supplied}" in
@SELECTION@
    esac
    # Tool names were restricted to the release name alphabet; disable globbing.
    set -f
    for tool in $tools; do set -- "$@" --tool "$tool"; done
    "$@"
}

install_tools() {
    "$installer" install --host-root "$host_root"
}"##;

/// The six accepted uname results map to four release platform keys.
pub fn launcher_platform(os: &str, arch: &str) -> (platform: Option<&'static str>)
    ensures match platform { Some(p) => Some(p@), None => None::<Seq<char>> } == (
        if os@ == "Darwin"@ && (arch@ == "arm64"@ || arch@ == "aarch64"@) { Some("macos-aarch64"@) }
        else if os@ == "Darwin"@ && arch@ == "x86_64"@ { Some("macos-x86_64"@) }
        else if os@ == "Linux"@ && (arch@ == "arm64"@ || arch@ == "aarch64"@) { Some("linux-aarch64"@) }
        else if os@ == "Linux"@ && arch@ == "x86_64"@ { Some("linux-x86_64"@) }
        else { None }),
{
    let arm = same_text(arch, "arm64") || same_text(arch, "aarch64");
    if same_text(os, "Darwin") && arm { Some("macos-aarch64") }
    else if same_text(os, "Darwin") && same_text(arch, "x86_64") { Some("macos-x86_64") }
    else if same_text(os, "Linux") && arm { Some("linux-aarch64") }
    else if same_text(os, "Linux") && same_text(arch, "x86_64") { Some("linux-x86_64") }
    else { None }
}

/// The verified installer advertises this version of the release handoff.
pub fn native_release_protocol(bytes: &[u8]) -> (selected: bool)
    ensures selected == (bytes@ == "launch-release-v1".spec_bytes()),
{
    same_adoption_contents(bytes, "launch-release-v1".as_bytes())
}

/// The lock supplies distinct platform keys in order. Borrow just the keys
/// whose own installer section declares the complete handoff protocol.
pub fn record_protocol<'a>(native: &mut Vec<&'a str>, key: &'a str, section: Option<&[u8]>)
    ensures final(native)@ == if section matches Some(bytes)
        && bytes@ == "launch-release-v1".spec_bytes() {
        old(native)@.push(key)
    } else { old(native)@ },
{
    if let Some(bytes) = section {
        if native_release_protocol(bytes) { native.push(key); }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LaunchStep { FetchManifest, Regular, Size, Digest, Adopt, Install }

pub fn native_release_steps() -> (ordered: [LaunchStep; 6])
    ensures ordered@ == seq![LaunchStep::FetchManifest, LaunchStep::Regular, LaunchStep::Size,
        LaunchStep::Digest, LaunchStep::Adopt, LaunchStep::Install],
{
    [LaunchStep::FetchManifest, LaunchStep::Regular, LaunchStep::Size, LaunchStep::Digest,
     LaunchStep::Adopt, LaunchStep::Install]
}

/// Shell calls stop at their first error. Only the release launcher can adopt a new lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseProtocol { Legacy, Mixed, Native }

/// The producer only records modern declarations observed in the selected platform assets.
pub fn release_protocol(locked: bool, modern: usize, platforms: usize) -> (mode: ReleaseProtocol)
    ensures (mode is Legacy) == (locked || modern == 0),
        (mode is Native) == (!locked && modern > 0 && modern == platforms),
        (mode is Mixed) == (!locked && modern > 0 && modern != platforms),
{
    if locked || modern == 0 { ReleaseProtocol::Legacy }
    else if modern == platforms { ReleaseProtocol::Native }
    else { ReleaseProtocol::Mixed }
}

/// Only a mixed launcher renders a platform guard. Keep the actual keys
/// attached to the count, including when two releases have equal counts.
pub fn dispatch_plan<'a>(locked: bool, native: &'a [&'a str], total: usize)
    -> (plan: (ReleaseProtocol, &'a [&'a str]))
    ensures (plan.0 is Legacy) == (locked || native.len() == 0),
        (plan.0 is Native) == (!locked && native.len() > 0 && native.len() == total),
        (plan.0 is Mixed) == (!locked && native.len() > 0 && native.len() != total),
        if plan.0 is Mixed { plan.1@ == native@ } else { plan.1.len() == 0 },
{
    let mode = release_protocol(locked, native.len(), total);
    match mode {
        ReleaseProtocol::Mixed => (mode, native),
        _ => (mode, &[]),
    }
}

pub fn launcher_steps(bound_lock: bool) -> (steps: [&'static str; 3])
    ensures if bound_lock {
        steps[0]@ == "verify_lock"@ && steps[1]@ == "prepare_installer"@ && steps[2]@ == "install_tools"@
    } else {
        steps[0]@ == "prepare_installer"@ && steps[1]@ == "adopt_manifest"@ && steps[2]@ == "install_tools"@
    },
{
    if bound_lock { ["verify_lock", "prepare_installer", "install_tools"] }
    else { ["prepare_installer", "adopt_manifest", "install_tools"] }
}

pub fn http_platform(os:&str, arch:&str) -> (out:Option<(&'static str,&'static str)>)
    ensures out == if os@ == "linux"@ && arch@ == "x86_64"@ { Some(("linux-x64","linux-x86_64")) }
        else if os@ == "linux"@ && arch@ == "aarch64"@ { Some(("linux-arm64","linux-aarch64")) }
        else if os@ == "macos"@ && arch@ == "aarch64"@ { Some(("macos-arm64","macos-aarch64")) }
        else if os@ == "macos"@ && arch@ == "x86_64"@ { Some(("macos-x64","macos-x86_64")) }
        else { None },
{
    proof {reveal_strlit("linux");reveal_strlit("macos");reveal_strlit("aarch64");reveal_strlit("x86_64");}
    if os == "linux" && arch == "x86_64" {Some(("linux-x64","linux-x86_64"))}
    else if os == "linux" && arch == "aarch64" {Some(("linux-arm64","linux-aarch64"))}
    else if os == "macos" && arch == "aarch64" {Some(("macos-arm64","macos-aarch64"))}
    else if os == "macos" && arch == "x86_64" {Some(("macos-x64","macos-x86_64"))}
    else {None}
}

pub fn destination_file(present:bool, regular:bool) -> (ok:bool)
    ensures ok == (!present || regular),
{ !present || regular }

/// A missing path needs no type probe. Only an admitted destination may create
/// its parent and report a fresh presence observation for the backup decision.
pub fn prepare_destination<E, R, D, P>(present: bool, regular: R, invalid: D, prepare: P)
    -> (out: Result<bool,E>)
    where R: FnOnce() -> bool, D: FnOnce() -> E, P: FnOnce() -> Result<bool,E>,
    requires present ==> regular.requires(()), invalid.requires(()), prepare.requires(()),
    ensures if !present { prepare.ensures((),out) } else {
        exists|file: bool| #[trigger] regular.ensures((),file) && if file {
            prepare.ensures((),out)
        } else { out matches Err(e) && invalid.ensures((),e) }
    },
{
    let file = present && regular();
    require(destination_file(present, file), invalid)?;
    prepare()
}

pub fn installed_identity(before:(u64,u64), after:(u64,u64), expected:&str, observed:&str) -> (ok:bool)
    ensures ok == (before == after && expected@ == observed@),
{ before.0 == after.0 && before.1 == after.1 && expected == observed }

/// Check the name against the open descriptor after reading. Even an identical
/// replacement file is not the object whose contents we just measured.
pub fn checked_install<F>(opened:(u64,u64), expected:&str, measured:Result<(String,u64),String>, lookup:F)
    -> (out:Result<(String,u64),String>)
    where F:FnOnce()->Result<(u64,u64),String>,
    requires measured is Ok ==> lookup.requires(()),
    ensures match measured {
        Err(e) => out == Err::<(String,u64),String>(e),
        Ok((digest,size)) => exists|r:Result<(u64,u64),String>| #[trigger] lookup.ensures((),r)
            && match r {
                Err(e) => out == Err::<(String,u64),String>(e),
                Ok(found) => if opened == found && expected@ == digest@ { out == Ok::<(String,u64),String>((digest,size)) }
                    else { out matches Err(e) && e@ == "installed asset changed or its digest differs from the release pin"@ },
            },
    },
{
    let (digest,size) = measured?;
    let now = lookup();
    assert(lookup.ensures((),now));
    if installed_identity(opened,now?,expected,&digest) { Ok((digest,size)) }
    else { Err("installed asset changed or its digest differs from the release pin".to_string()) }
}

/// The selected name must match before resolving the directory a second time.
pub fn installed_location<E,F>(selected:bool, resolve:F) -> (out:Result<bool,E>)
    where F:FnOnce()->Result<bool,E>,
    requires selected ==> resolve.requires(()),
    ensures if selected { resolve.ensures((),out) } else { out == Ok::<bool,E>(false) },
{
    if selected { resolve() } else { Ok(false) }
}

pub fn exact_pin(version:Option<&str>, expected:&str) -> (ok:bool)
    ensures ok == (version matches Some(v) && v@ == expected@),
{ match version {Some(v) => v == expected, None => false} }

/// A version is meaningful only when the client selected one configuration.
pub fn selected_pin<T>(records:&[T]) -> (out:Result<&T,&'static str>)
    ensures out == if records.len() == 1 { Ok(&records[0]) }
        else { Err("expected one selected mise version") },
{
    if records.len() == 1 { Ok(&records[0]) } else { Err("expected one selected mise version") }
}

/// Do not look up another version's configuration. For a matching version,
/// preserve any error while resolving the selected source.
pub fn matches_pin<E,F>(version:Option<&str>, expected:&str, source:F) -> (out:Result<bool,E>)
    where F:FnOnce()->Result<bool,E>,
    requires source.requires(()),
    ensures if version matches Some(v) && v@ == expected@ { source.ensures((),out) }
        else { out == Ok::<bool,E>(false) },
{
    if exact_pin(version,expected) { source() } else { Ok(false) }
}

/// A mode is usable only for the regular file whose contents were checked.
pub fn reusable_file<E,V,M>(regular:bool, verify:V, mode:M) -> (out:Result<bool,E>)
    where V:FnOnce()->bool, M:FnOnce()->Result<u32,E>,
    requires regular ==> verify.requires(()), mode.requires(()),
    ensures if !regular { out == Ok::<bool,E>(false) }
        else { exists|valid:bool| #[trigger] verify.ensures((),valid) && if valid {
            exists|r:Result<u32,E>| #[trigger] mode.ensures((),r) && match r {
                Err(error) => out == Err::<bool,E>(error),
                Ok(bits) => out == Ok::<bool,E>(bits & 0o111 != 0),
            }
        } else { out == Ok::<bool,E>(false) } },
{
    if !regular { return Ok(false); }
    let valid = verify();
    assert(verify.ensures((),valid));
    if !valid { return Ok(false); }
    let observed = mode();
    assert(mode.ensures((),observed));
    Ok(reuse_payload(Some(observed?)))
}

pub fn overlap(inside:bool, contains:bool) -> (conflict:bool)
    ensures conflict == (inside || contains),
{ inside || contains }

pub fn missing_path(link:bool, parent:bool, name:bool) -> (error:Option<&'static str>)
    ensures error == if link { Some("unresolvable symbolic link") } else if !parent { Some("invalid installation root") }
        else if !name { Some("invalid installation component") } else { None },
{
    if link { Some("unresolvable symbolic link") } else if !parent { Some("invalid installation root") }
    else if !name { Some("invalid installation component") } else { None }
}

pub fn handoff(kind:&str) -> (choice:SourceMode)
    ensures choice == if kind@ == "directory"@ { SourceMode::Directory }
        else if kind@ == "https"@ {SourceMode::Https} else {SourceMode::Invalid},
{
    if kind == "directory" {SourceMode::Directory}
    else if kind == "https" {SourceMode::Https} else {SourceMode::Invalid}
}

pub fn verifier_separator(words:&[String]) -> (stop:Option<usize>)
    ensures match stop {
        Some(n) => 0 < n < words.len() && words[0]@ == "fetch-published"@ && words[n as int]@ == "--"@
            && forall|j:int| 1 <= j < n ==> #[trigger] words[j]@ != "--"@,
        None => words.len() == 0 || words[0]@ != "fetch-published"@
            || forall|j:int| 1 <= j < words.len() ==> #[trigger] words[j]@ != "--"@,
    },
{
    if words.is_empty() || words[0].as_str() != "fetch-published" {return None;}
    let mut i = 1usize;
    while i < words.len()
        invariant 1 <= i <= words.len(), words[0]@ == "fetch-published"@, forall|j:int| 1 <= j < i ==> #[trigger] words[j]@ != "--"@,
        decreases words.len()-i,
    {
        if words[i].as_str() == "--" {return Some(i);}
        i += 1;
    }
    None
}

pub enum SourceMode { Directory, Https, Invalid }
pub fn source_mode(directory: bool, url: bool, curl: bool) -> (choice: SourceMode)
    ensures (choice is Directory) == (directory && !url && !curl),
        (choice is Https) == (!directory && url),
{
    if directory && !url && !curl { SourceMode::Directory }
    else if !directory && url { SourceMode::Https } else { SourceMode::Invalid }
}

pub fn promotion<'a>(from: Option<&'a String>, to: Option<&'a String>)
    -> (choice: Result<Option<(&'a String, &'a String)>, ()>)
    ensures choice == match (from,to) {
        (None,None) => Ok(None), (Some(a),Some(b)) => Ok(Some((a,b))), _ => Err(()),
    },
{
    match (from,to) {
        (None,None) => Ok(None), (Some(a),Some(b)) => Ok(Some((a,b))), _ => Err(()),
    }
}

/// Each adapter reports the result of the specific filesystem or Git operation.
/// A false observation preserves the object and stops further work.
pub trait Transaction<S: Copy, E> {
    spec fn observations(&self) -> Seq<(S, Result<bool, E>)>;

    fn apply(&mut self, step: S) -> (out: Result<bool, E>)
        ensures final(self).observations() == old(self).observations().push((step, out));
}

pub open spec fn accepted_prefix<S,E>(steps: Seq<S>, trace: Seq<(S, Result<bool,E>)>, start: int, n: int) -> bool {
    &&& start >= 0 && 0 <= n <= steps.len() && start + n <= trace.len()
    &&& forall|i: int| 0 <= i < n ==> #[trigger] trace[start+i] == (steps[i], Ok::<bool,E>(true))
}

pub fn run_transaction<S: Copy,E,T: Transaction<S,E>>(steps: &[S], transaction: &mut T) -> (out: Result<bool,E>)
    ensures ({
        let start = old(transaction).observations().len() as int;
        let trace = final(transaction).observations();
        let count = trace.len() - start;
        &&& trace.take(start) == old(transaction).observations()
        &&& if out == Ok::<bool,E>(true) {
            count == steps.len() && accepted_prefix(steps@,trace,start,count)
        } else {
            0 < count <= steps.len() && accepted_prefix(steps@,trace,start,count-1)
                && trace.last() == (steps[count-1],out)
        }
    }),
{
    let ghost start = transaction.observations().len() as int;
    let mut i=0;
    while i < steps.len()
        invariant i <= steps.len(),
            transaction.observations().take(start) == old(transaction).observations(),
            transaction.observations().len() == start + i,
            accepted_prefix(steps@,transaction.observations(),start,i as int),
        decreases steps.len()-i,
    {
        let ghost prior = transaction.observations();
        let out = transaction.apply(steps[i]);
        assert(transaction.observations().take(start) =~= prior.take(start));
        assert(accepted_prefix(steps@, transaction.observations(), start, i as int));
        match out {
            Ok(true) => { i+=1; }
            other => { return other; }
        }
    }
    Ok(true)
}

#[derive(Clone,Copy)]
pub enum PackageStep { Clean, Commit, Rename }
pub fn package_steps() -> (steps: [PackageStep;3])
    ensures steps[0] is Clean, steps[1] is Commit, steps[2] is Rename,
{ [PackageStep::Clean, PackageStep::Commit, PackageStep::Rename] }

#[derive(Clone,Copy)]
pub enum StageStep { MarkPublishing, PublishEntries, MarkPrepared, Release }
pub fn stage_steps() -> (steps: [StageStep;4])
    ensures steps[0] is MarkPublishing, steps[1] is PublishEntries, steps[2] is MarkPrepared, steps[3] is Release,
{ [StageStep::MarkPublishing, StageStep::PublishEntries, StageStep::MarkPrepared, StageStep::Release] }

#[derive(Clone,Copy)]
pub enum DiscardStep { DirectoryAge, Lease, Owner, Inventory, RemoveFiles, RemoveMarker, RemoveDirectory }
pub fn discard_steps() -> (steps: [DiscardStep;7])
    ensures steps[0] is DirectoryAge, steps[1] is Lease, steps[2] is Owner, steps[3] is Inventory,
        steps[4] is RemoveFiles, steps[5] is RemoveMarker, steps[6] is RemoveDirectory,
{ [DiscardStep::DirectoryAge, DiscardStep::Lease, DiscardStep::Owner, DiscardStep::Inventory,
   DiscardStep::RemoveFiles, DiscardStep::RemoveMarker, DiscardStep::RemoveDirectory] }

pub struct OptionWord {
    pub key: usize,
    pub value: Option<usize>,
}

pub open spec fn follows(words: Seq<String>, parsed: Seq<OptionWord>, stop: int) -> bool {
    &&& 1 <= stop <= words.len()
    &&& (parsed.len() == 0 ==> stop == 1)
    &&& forall|i: int| 0 <= i < parsed.len() ==> {
        let entry = #[trigger] parsed[i];
        let next = if i + 1 < parsed.len() { parsed[i+1].key as int } else { stop };
        &&& 1 <= entry.key < stop
        &&& i == 0 ==> entry.key == 1
        &&& if words[entry.key as int]@ == "--replace"@ {
            entry.value.is_none() && next == entry.key + 1
        } else {
            entry.value.is_some() && entry.value.unwrap() == entry.key + 1 && next == entry.key + 2
        }
    }
}

/// Preserve command spelling until all option values have been consumed.
/// Returning indices keeps the native map's original keys and values.
pub fn option_words(words: &[String]) -> (result: Result<Vec<OptionWord>, usize>)
    requires words.len() > 0,
    ensures match result {
        Ok(entries) => follows(words@, entries@, words.len() as int),
        Err(index) => index + 1 == words.len() && words[index as int]@ != "--replace"@
            && exists|prefix: Seq<OptionWord>| follows(words@, prefix, index as int),
    },
{
    let mut entries: Vec<OptionWord> = Vec::new();
    let mut at = 1usize;
    while at < words.len()
        invariant 1 <= at <= words.len(), follows(words@, entries@, at as int),
        decreases words.len() - at,
    {
        let key = at;
        let flag = same_text(words[key].as_str(), "--replace");
        at += 1;
        let value = if flag { None } else {
            if at == words.len() {
                assert(exists|prefix: Seq<OptionWord>| follows(words@, prefix, key as int)) by {
                    assert(follows(words@, entries@, key as int));
                }
                return Err(key);
            }
            let value = at;
            at += 1;
            Some(value)
        };
        let ghost before = entries@;
        entries.push(OptionWord { key, value });
        assert forall|i: int| 0 <= i < before.len() implies
            #[trigger] entries@[i].key == before[i].key by {
            assert(entries@[i] == before[i]);
        }
        assert(follows(words@, entries@, at as int)) by {
            assert forall|i: int| 0 <= i < entries.len() implies {
                let entry = #[trigger] entries@[i];
                let next = if i + 1 < entries.len() { entries@[i+1].key as int } else { at as int };
                &&& 1 <= entry.key < at
                &&& i == 0 ==> entry.key == 1
                &&& if words[entry.key as int]@ == "--replace"@ {
                    entry.value.is_none() && next == entry.key + 1
                } else {
                    entry.value.is_some() && entry.value.unwrap() == entry.key + 1 && next == entry.key + 2
                }
            } by {
                if i < before.len() {
                    assert(entries@[i] == before[i]);
                    if i+1 < before.len() { assert(entries@[i+1] == before[i+1]); }
                }
            }
        }
    }
    Ok(entries)
}

pub fn installer_name() -> (name: &'static str)
    ensures name@ == "chrono-distribution"@,
{ "chrono-distribution" }

pub enum Destination { Accepted, Prefix, Name, Duplicate }

/// Observe both the entire raw destination and the actual membership insertion.
pub fn destination(raw: &[u8], first: bool) -> (result: Destination)
    ensures ({
        let prefix = ".chrono-harness/bin/".spec_bytes();
        let prefixed = raw.len() >= prefix.len() && raw@.take(prefix.len() as int) == prefix;
        let named = release_name(raw@.skip(prefix.len() as int));
        &&& (result is Prefix) == !prefixed
        &&& (result is Name) == (prefixed && !named)
        &&& (result is Duplicate) == (prefixed && named && !first)
        &&& (result is Accepted) == (prefixed && named && first)
    }),
{
    let prefix = ".chrono-harness/bin/".as_bytes();
    if raw.len() < prefix.len() { return Destination::Prefix; }
    let (head,leaf) = raw.split_at(prefix.len());
    if !same_adoption_contents(head,prefix) { return Destination::Prefix; }
    if !valid_name(leaf) { return Destination::Name; }
    if !first { Destination::Duplicate } else { Destination::Accepted }
}

pub enum ProductCommand { Pack, Assemble, Adopt, Install, Maintain, InstallHttp, FetchRelease, FetchPublished }
pub fn product_command(name: &str) -> (cmd: Option<ProductCommand>)
    ensures match cmd {
        Some(ProductCommand::Pack) => name@ == "pack"@,
        Some(ProductCommand::Assemble) => name@ == "assemble"@,
        Some(ProductCommand::Adopt) => name@ == "adopt"@,
        Some(ProductCommand::Install) => name@ == "install"@,
        Some(ProductCommand::Maintain) => name@ == "maintain"@,
        Some(ProductCommand::InstallHttp) => name@ == "install-http"@,
        Some(ProductCommand::FetchRelease) => name@ == "fetch-release"@,
        Some(ProductCommand::FetchPublished) => name@ == "fetch-published"@,
        None => name@ != "pack"@ && name@ != "assemble"@ && name@ != "adopt"@
            && name@ != "install"@ && name@ != "maintain"@ && name@ != "install-http"@ && name@ != "fetch-release"@ && name@ != "fetch-published"@,
    },
{
    if same_text(name, "pack") { Some(ProductCommand::Pack) }
    else if same_text(name, "assemble") { Some(ProductCommand::Assemble) }
    else if same_text(name, "adopt") { Some(ProductCommand::Adopt) }
    else if same_text(name, "install") { Some(ProductCommand::Install) }
    else if same_text(name, "maintain") { Some(ProductCommand::Maintain) }
    else if same_text(name, "fetch-published") { Some(ProductCommand::FetchPublished) }
    else if same_text(name, "fetch-release") { Some(ProductCommand::FetchRelease) }
    else if same_text(name, "install-http") { Some(ProductCommand::InstallHttp) }
    else { None }
}

/// A legacy upload can omit its digest. Any supplied digest and the byte count must agree.
pub fn published_bytes(size: u64, declared_size: u64, digest: Option<&str>, observed: &str)
    -> (accepted: bool)
    ensures accepted == (size == declared_size && match digest {
        Some(sha) => sha@ == observed@, None => true,
    }),
{
    size == declared_size && match digest { Some(sha) => same_text(sha, observed), None => true }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FetchStep { Acquire, VerifyTransport, VerifyContents }

/// A caller may install the staged file only after all three observations have succeeded in order.
pub fn validate_fetch<E, T: Transaction<FetchStep,E>>(io: &mut T) -> (out: Result<bool,E>)
    ensures out == Ok::<bool,E>(true) ==> (
        final(io).observations().len() == old(io).observations().len() + 3
        && accepted_prefix(seq![FetchStep::Acquire, FetchStep::VerifyTransport, FetchStep::VerifyContents],
            final(io).observations(), old(io).observations().len() as int, 3)),
{
    let steps = [FetchStep::Acquire, FetchStep::VerifyTransport, FetchStep::VerifyContents];
    assert(steps@ =~= seq![FetchStep::Acquire, FetchStep::VerifyTransport, FetchStep::VerifyContents]);
    run_transaction(&steps, io)
}

/// Only an expired redirect before the third attempt requests a fresh canonical URL.
pub fn retry_expired_redirect(exit: i32, http: &str, attempt: u8) -> (retry: bool)
    ensures retry == (exit == 22 && http@ == "618"@ && 1 <= attempt && attempt < 3),
{
    exit == 22 && same_text(http, "618") && 1 <= attempt && attempt < 3
}

pub enum Download { Done, Retry, Fail }

/// A request reports curl's outcome. Only a 618 redirect on an earlier
/// attempt may cause another request, always with cache bypass enabled.
pub trait Transport<E> {
    spec fn requests(&self) -> Seq<(u8, bool, Result<(),(E,i32,String)>)>;
    fn request(&mut self, attempt:u8, refresh:bool) -> (out:Result<(),(E,i32,String)>)
        requires 1 <= attempt <= 3, refresh == (attempt > 1),
        ensures final(self).requests() == old(self).requests().push((attempt, refresh, out));
}

pub open spec fn retried<E>(row:(u8,bool,Result<(),(E,i32,String)>), number:int) -> bool {
    row.0 == number && row.1 == (number > 1) && (row.2 matches Err((_,code,http)) && code == 22 && http@ == "618"@)
}

pub fn download_attempts<E,T:Transport<E>>(io:&mut T) -> (out:Result<(),E>)
    ensures ({
        let start = old(io).requests().len() as int;
        let log = final(io).requests();
        let count = log.len() - start;
        &&& log.take(start) == old(io).requests()
        &&& 1 <= count <= 3
        &&& forall|i:int| 0 <= i < count-1 ==> retried(#[trigger] log[start+i],i+1)
        &&& log.last().0 == count
        &&& log.last().1 == (count > 1)
        &&& match log.last().2 {
            Ok(()) => out == Ok::<(),E>(()),
            Err((error,code,http)) => out == Err::<(),E>(error) && (count == 3 || code != 22 || http@ != "618"@),
        }
    }),
{
    let ghost start = io.requests().len() as int;
    let mut attempt = 1u8;
    loop
        invariant start == old(io).requests().len(), 1 <= attempt <= 3, io.requests().len() == start + attempt - 1,
            io.requests().take(start) == old(io).requests(),
            forall|i:int| 0 <= i < attempt-1 ==> retried(#[trigger] io.requests()[start+i],i+1),
        decreases 4 - attempt,
    {
        let ghost prior = io.requests();
        let response = io.request(attempt,attempt > 1);
        assert(io.requests().take(start) =~= prior.take(start));
        assert(forall|i:int| 0 <= i < attempt-1 ==> retried(#[trigger] io.requests()[start+i],i+1));
        match response {
            Ok(()) => return Ok(()),
            Err((error,code,http)) => {
                if !matches!(download_result(false,code,http.as_str(),attempt),Download::Retry) { return Err(error); }
                assert(retried(io.requests().last(),attempt as int));
                attempt += 1;
            }
        }
    }
}

pub fn download_result(success: bool, code: i32, http: &str, attempt: u8) -> (out: Download)
    ensures (out is Done) == success,
        (out is Retry) == (!success && code == 22 && http@ == "618"@ && 1 <= attempt < 3),
        (out is Fail) == (!success && !(code == 22 && http@ == "618"@ && 1 <= attempt < 3)),
{
    if success { Download::Done }
    else if retry_expired_redirect(code,http,attempt) { Download::Retry }
    else { Download::Fail }
}

pub enum Expected<'a,D> { Hash(&'a str), Document(D) }

pub fn expectation<'a>(hash: Option<&'a str>, path: Option<&'a str>) -> (out: Option<Expected<'a,&'a str>>)
    ensures match (hash,path) {
        (Some(h),None) => if h.spec_bytes().len() == 64
            && (forall|i:int| 0 <= i < 64 ==> hex_digit(#[trigger] h.spec_bytes()[i]))
            { out == Some(Expected::<&str>::Hash(h)) } else { out is None },
        (None,Some(p)) => out == Some(Expected::Document(p)),
        _ => out is None,
    },
{
    match (hash,path) {
        (Some(h),None) if valid_hex(h.as_bytes(),64) => Some(Expected::Hash(h)),
        (None,Some(p)) => Some(Expected::Document(p)),
        _ => None,
    }
}

pub fn published_tag(draft: bool, actual:&str, requested:&str) -> (found:bool)
    ensures found == (!draft && actual@ == requested@),
{ !draft && same_text(actual,requested) }

pub fn unique_upload(duplicate: bool, state: &str) -> (ok:bool)
    ensures ok == (!duplicate && state@ == "uploaded"@),
{ !duplicate && same_text(state,"uploaded") }

/// Only the pinned platform URL and a destination owned exclusively by the component are eligible.
pub fn managed_member(member: bool, reserved: bool, pinned: &str, expected: &str) -> (accept: bool)
    ensures accept == (member && !reserved && pinned@ == expected@),
{
    member && !reserved && same_text(pinned, expected)
}

/// Inspected in directory order; no deletion starts until every member was accepted.
pub enum CleanupEntry { Marker, Remove, Preserve }

pub fn cleanup_entry(marker: bool, regular: bool, name: &[u8]) -> (action: CleanupEntry)
    ensures (action is Marker) == marker,
        (action is Remove) == (!marker && regular && (
            name@ == "release.json".spec_bytes() || name@ == "lock".spec_bytes()
            || name@ == "launcher".spec_bytes() || staging::numbered(name@, "backup-".spec_bytes())
            || staging::numbered(name@, "payload-".spec_bytes()))),
{
    if marker { CleanupEntry::Marker }
    else if stage_file(name,regular) { CleanupEntry::Remove }
    else { CleanupEntry::Preserve }
}

/// A new link establishes ownership. Only an existing link needs inspection.
pub fn claim_marker<E,F,U>(linked: Result<(),(bool,E)>, inspect: F, foreign: U)
    -> (out: Result<(),E>)
    where F: FnOnce() -> Result<bool,E>, U: FnOnce() -> E,
    requires inspect.requires(()), foreign.requires(()),
    ensures match linked {
        Ok(()) => out == Ok::<(),E>(()),
        Err((false,e)) => out == Err::<(),E>(e),
        Err((true,_)) => exists|r:Result<bool,E>| #[trigger] inspect.ensures((),r) &&
            match r {
                Err(e) => out == Err::<(),E>(e),
                Ok(true) => out == Ok::<(),E>(()),
                Ok(false) => out matches Err(e) && foreign.ensures((),e),
            },
    },
{
    match linked {
        Ok(()) => Ok(()),
        Err((false,e)) => Err(e),
        Err((true,_)) => {
            let owner = inspect();
            assert(inspect.ensures((),owner));
            require(owner?,foreign)
        }
    }
}

/// Gate markers require matching ownership. Rollback requires a present destination.
/// In both cases propagate the original observation or removal error.
pub fn unlink_if<E,F>(approved: Result<bool,E>, unlink: F) -> (out: Result<(),E>)
    where F: FnOnce() -> Result<(),E>,
    requires unlink.requires(()),
    ensures match approved {
        Ok(true) => unlink.ensures((),out),
        Ok(false) => out == Ok::<(),E>(()),
        Err(e) => out == Err::<(),E>(e),
    },
{
    if approved? { unlink() } else { Ok(()) }
}

/// Inventory must finish before any file can be removed.
pub fn record_entry<T>(files: &mut Vec<T>, item:T, action:CleanupEntry) -> (proceed:bool)
    ensures proceed == !(action is Preserve),
        final(files)@ == if action is Remove { old(files)@.push(item) } else { old(files)@ },
{
    match action {
        CleanupEntry::Marker => true,
        CleanupEntry::Preserve => false,
        CleanupEntry::Remove => { files.push(item); true }
    }
}

/// Only non-markers need a type observation. Preserve the original lookup error.
pub fn entry_regular<E,F: FnOnce() -> Result<bool,E>>(marker: bool, inspect: F)
    -> (out: Result<bool,E>)
    requires !marker ==> inspect.requires(()),
    ensures if marker { out == Ok::<bool,E>(false) } else { inspect.ensures((),out) },
{
    if marker { Ok(false) } else { inspect() }
}

/// Directory order is supplied by the host. Consume one observation at a time so
/// an unknown member stops the scan before a later filesystem error can mask it.
pub trait StageEntries<T,E> {
    spec fn pending(&self) -> Seq<Result<(T,CleanupEntry),E>>;

    fn next(&mut self) -> (item: Option<Result<(T,CleanupEntry),E>>)
        ensures if old(self).pending().len() == 0 {
            item is None && final(self).pending() == old(self).pending()
        } else {
            item == Some(old(self).pending().first()) &&
                final(self).pending() == old(self).pending().drop_first()
        };
}

pub open spec fn inventory_result<T,E>(pending: Seq<Result<(T,CleanupEntry),E>>, files: Seq<T>)
    -> (Result<bool,E>, Seq<T>, Seq<Result<(T,CleanupEntry),E>>)
    decreases pending.len(),
{
    if pending.len() == 0 { (Ok(true), files, pending) } else {
        let tail = pending.drop_first();
        match pending.first() {
            Err(e) => (Err(e), files, tail),
            Ok((_, CleanupEntry::Preserve)) => (Ok(false), files, tail),
            Ok((_, CleanupEntry::Marker)) => inventory_result(tail, files),
            Ok((path, CleanupEntry::Remove)) => inventory_result(tail, files.push(path)),
        }
    }
}

pub fn inventory<T,E,S: StageEntries<T,E>>(entries: &mut S, files: &mut Vec<T>)
    -> (out: Result<bool,E>)
    ensures (out, final(files)@, final(entries).pending()) ==
        inventory_result(old(entries).pending(), old(files)@),
{
    loop
        invariant inventory_result(entries.pending(), files@) ==
            inventory_result(old(entries).pending(), old(files)@),
        decreases entries.pending().len(),
    {
        match entries.next() {
            None => return Ok(true),
            Some(Err(error)) => return Err(error),
            Some(Ok((path, action))) => {
                if !record_entry(files, path, action) { return Ok(false); }
            }
        }
    }
}

/// checked_map over unit results needs no per-file output storage.
pub fn remove_files<'a,T,E,F: Fn(&'a T) -> Result<(),E>>(files: &'a [T], remove: F)
    -> (out: Result<bool,E>)
    requires forall|i:int| 0 <= i < files.len() ==> remove.requires((&files[i],)),
    ensures match out {
        Ok(done) => done && forall|i:int| 0 <= i < files.len() ==>
            remove.ensures((&files[i],),Ok(())),
        Err(e) => exists|i:int| 0 <= i < files.len() &&
            remove.ensures((&files[i],),Err(e)) &&
            forall|j:int| 0 <= j < i ==> remove.ensures((&files[j],),Ok(())),
    },
{
    match mise_install::checked_map(files, remove) {
        Ok(_values) => {
            assert forall|i:int| 0 <= i < files.len() implies
                remove.ensures((&files[i],),Ok(())) by {
                assert(_values[i] == ());
            }
            Ok(true)
        }
        Err(error) => {
            proof {
                let prior = choose|xs:Seq<()>| #![trigger xs.len()]
                    xs.len() < files.len() && remove.ensures((&files[xs.len() as int],),Err(error))
                    && forall|i:int| 0 <= i < xs.len() ==> remove.ensures((&files[i],),Ok(#[trigger] xs[i]));
                assert forall|i:int| 0 <= i < prior.len() implies
                    remove.ensures((&files[i],),Ok(())) by {
                    assert(prior[i] == ());
                }
                assert(remove.ensures((&files[prior.len() as int],),Err(error)));
            }
            Err(error)
        }
    }
}

/// A missing or busy gate yields no work. An acquisition error is not an empty inventory.
pub fn maintain_gate<G,E,A,W>(seconds: u64, invalid: E, acquire: A, work: W)
    -> (out: Result<usize,E>)
    where A: FnOnce() -> Result<Option<G>,E>, W: FnOnce(G) -> Result<usize,E>,
    requires acquire.requires(()), forall|gate:G| work.requires((gate,)),
    ensures if seconds == 0 { out == Err::<usize,E>(invalid) } else {
        ||| (out == Ok::<usize,E>(0) && acquire.ensures((), Ok::<Option<G>,E>(None)))
        ||| (exists|e:E| out == Err::<usize,E>(e) && acquire.ensures((), Err::<Option<G>,E>(e)))
        ||| (exists|gate:G| acquire.ensures((), Ok::<Option<G>,E>(Some(gate))) && work.ensures((gate,),out))
    },
{
    if !positive_retention(seconds) { return Err(invalid); }
    match acquire()? { None => Ok(0), Some(gate) => work(gate) }
}

/// Preserve non-stage names, including malformed bytes. Only completed removals count.
pub fn count_stage<E,F,H>(before: usize, name: &[u8], overflow: H, discard: F)
    -> (out: Result<usize,E>)
    where F: FnOnce() -> Result<bool,E>, H: FnOnce() -> E,
    requires discard.requires(()), overflow.requires(()),
    ensures if !staging::stage_candidate(name@) { out == Ok::<usize,E>(before) } else {
        ||| (discard.ensures((), Ok::<bool,E>(false)) && out == Ok::<usize,E>(before))
        ||| (discard.ensures((), Ok::<bool,E>(true)) && if before == usize::MAX {
            out matches Err(e) && overflow.ensures((), e)
        } else { out == Ok::<usize,E>((before + 1) as usize) })
        ||| (exists|e:E| out == Err::<usize,E>(e) && discard.ensures((), Err::<bool,E>(e)))
    },
{
    if !stage_name(name) || !discard()? { return Ok(before); }
    if before == usize::MAX { Err(overflow()) } else { Ok(before + 1) }
}

pub fn positive_retention(seconds: u64) -> (ok: bool)
    ensures ok == (seconds > 0),
{ seconds > 0 }

pub fn command_option(cmd: &ProductCommand, key: &str, count: usize) -> (ok: bool)
    ensures ok == (count > 0 && (count == 1 || key@ == "--input"@ || key@ == "--tool"@) && match cmd {
        ProductCommand::Pack => key@ == "--root"@
            || key@ == "--asset-root"@
            || key@ == "--plan"@
            || key@ == "--output"@,
        ProductCommand::Assemble => key@ == "--input"@
            || key@ == "--output"@
            || key@ == "--source-dir"@
            || key@ == "--base-url"@
            || key@ == "--curl"@
            || key@ == "--from-version"@
            || key@ == "--version"@,
        ProductCommand::Adopt => key@ == "--host-root"@
            || key@ == "--manifest"@
            || key@ == "--source-dir"@
            || key@ == "--base-url"@
            || key@ == "--curl"@
            || key@ == "--tool"@
            || key@ == "--replace"@,
        ProductCommand::Install => key@ == "--host-root"@,
        ProductCommand::InstallHttp => key@ == "--host-root"@ || key@ == "--pin"@
            || key@ == "--repository"@ || key@ == "--program"@ || key@ == "--reserved"@,
        ProductCommand::FetchPublished => key@ == "--repository"@ || key@ == "--tag"@ || key@ == "--asset"@ || key@ == "--output"@,
        ProductCommand::FetchRelease => key@ == "--repository"@ || key@ == "--tag"@ || key@ == "--asset"@
            || key@ == "--output"@ || key@ == "--curl"@ || key@ == "--sha256"@ || key@ == "--expected-json"@,
        ProductCommand::Maintain => key@ == "--host-root"@ || key@ == "--keep-seconds"@,
    }),
{
    count > 0 && (count == 1 || same_text(key, "--input") || same_text(key, "--tool")) && match cmd {
        ProductCommand::Pack => same_text(key, "--root")
            || same_text(key, "--asset-root")
            || same_text(key, "--plan")
            || same_text(key, "--output"),
        ProductCommand::Assemble => same_text(key, "--input")
            || same_text(key, "--output")
            || same_text(key, "--source-dir")
            || same_text(key, "--base-url")
            || same_text(key, "--curl")
            || same_text(key, "--from-version")
            || same_text(key, "--version"),
        ProductCommand::Adopt => same_text(key, "--host-root")
            || same_text(key, "--manifest")
            || same_text(key, "--source-dir")
            || same_text(key, "--base-url")
            || same_text(key, "--curl")
            || same_text(key, "--tool")
            || same_text(key, "--replace"),
        ProductCommand::Install => same_text(key, "--host-root"),
        ProductCommand::InstallHttp => same_text(key, "--host-root") || same_text(key, "--pin")
            || same_text(key, "--repository") || same_text(key, "--program") || same_text(key, "--reserved"),
        ProductCommand::FetchPublished => same_text(key, "--repository") || same_text(key, "--tag") || same_text(key, "--asset") || same_text(key, "--output"),
        ProductCommand::FetchRelease => same_text(key, "--repository") || same_text(key, "--tag") || same_text(key, "--asset")
            || same_text(key, "--output") || same_text(key, "--curl") || same_text(key, "--sha256") || same_text(key, "--expected-json"),
        ProductCommand::Maintain => same_text(key, "--host-root")
            || same_text(key, "--keep-seconds"),
    }
}

/// Identity of the regular inode reported for the operation marker and this host's gate.
pub fn same_install_file(left_regular: bool, left_dev: u64, left_ino: u64,
    right_regular: bool, right_dev: u64, right_ino: u64) -> (same: bool)
    ensures same == (left_regular && right_regular && left_dev == right_dev && left_ino == right_ino),
{
    left_regular && right_regular && left_dev == right_dev && left_ino == right_ino
}

pub fn install_stage_expired(keep: u64, elapsed: Option<u64>) -> (ready: bool)
    ensures ready == (elapsed is Some && elapsed->Some_0 >= keep),
{
    match elapsed {Some(age) => age >= keep, None => false}
}

/// Only a directory needs an age observation. A future timestamp gives no age.
pub fn stage_directory<E,F>(directory: bool, keep: u64, age: F) -> (out: Result<bool,E>)
    where F: FnOnce() -> Result<Option<u64>,E>,
    requires directory ==> age.requires(()),
    ensures if !directory { out == Ok::<bool,E>(false) } else {
        exists|r: Result<Option<u64>,E>| #[trigger] age.ensures((),r) && match r {
            Err(e) => out == Err::<bool,E>(e),
            Ok(elapsed) => out == Ok::<bool,E>(elapsed is Some && elapsed->Some_0 >= keep),
        }
    },
{
    if !directory { return Ok(false); }
    let elapsed = age();
    assert(age.ensures((),elapsed));
    Ok(install_stage_expired(keep,elapsed?))
}

pub enum StageLock<T,E> { Acquired(T), Busy, Failed(E) }

/// A missing gate or a competing writer leaves the host alone. All other errors propagate.
pub fn maintenance_writer<T,E,M,L>(opened: Result<T,E>, missing: M, lock: L)
    -> (out: Result<Option<T>,E>)
    where M: FnOnce(&E) -> bool, L: FnOnce(T) -> StageLock<T,E>,
    requires forall|e: &E| missing.requires((e,)), forall|file:T| lock.requires((file,)),
    ensures match opened {
        Err(e) => exists|absent:bool| #[trigger] missing.ensures((&e,),absent)
            && out == if absent { Ok::<Option<T>,E>(None) } else { Err(e) },
        Ok(file) => exists|r:StageLock<T,E>| #[trigger] lock.ensures((file,),r)
            && out == match r {
                StageLock::Acquired(held) => Ok::<Option<T>,E>(Some(held)),
                StageLock::Busy => Ok(None),
                StageLock::Failed(e) => Err(e),
            },
    },
{
    match opened {
        Err(e) => {
            let absent = missing(&e);
            assert(missing.ensures((&e,),absent));
            if absent { Ok(None) } else { Err(e) }
        }
        Ok(file) => {
            let observation = lock(file);
            assert(lock.ensures((file,),observation));
            let mut held = None;
            retain_stage_lease(&mut held,observation)?;
            Ok(held)
        }
    }
}

/// Continue to the marker check only while holding the acquired file.
pub fn retain_stage_lease<T,E>(slot: &mut Option<T>, lock: StageLock<T,E>)
    -> (out: Result<bool,E>)
    ensures match lock {
        StageLock::Acquired(file) => *final(slot) == Some(file) && out == Ok::<bool,E>(true),
        StageLock::Busy => *final(slot) == *old(slot) && out == Ok::<bool,E>(false),
        StageLock::Failed(e) => *final(slot) == *old(slot) && out == Err::<bool,E>(e),
    },
{
    match lock {
        StageLock::Acquired(file) => { *slot = Some(file); Ok(true) }
        StageLock::Busy => Ok(false),
        StageLock::Failed(e) => Err(e),
    }
}

/// A missing prepared marker protects interrupted publication and its backups.
pub fn stage_owner<T,E,M,F>(marker: Result<T,E>, missing: M, compare: F)
    -> (out: Result<bool,E>)
    where M: FnOnce(&E) -> bool, F: FnOnce(T) -> Result<bool,E>,
    requires forall|e: &E| missing.requires((e,)), forall|t:T| compare.requires((t,)),
    ensures match marker {
        Ok(t) => compare.ensures((t,),out),
        Err(e) => exists|absent:bool| #[trigger] missing.ensures((&e,),absent)
            && out == if absent { Ok::<bool,E>(false) } else { Err(e) },
    },
{
    match marker {
        Ok(t) => compare(t),
        Err(e) => {
            let absent = missing(&e);
            assert(missing.ensures((&e,),absent));
            if absent { Ok(false) } else { Err(e) }
        },
    }
}

pub fn launcher_word(raw: &str) -> (option: LauncherOption)
    ensures (option is Host) == (raw@ == "--host-root"@),
        (option is Tool) == (raw@ == "--tool"@),
        (option is Replace) == (raw@ == "--replace"@),
{
    proof {
        reveal_strlit("--host-root"); reveal_strlit("--tool"); reveal_strlit("--replace");
        assert("--host-root"@.len() != "--tool"@.len());
        assert("--host-root"@.len() != "--replace"@.len());
        assert("--tool"@.len() != "--replace"@.len());
    }
    if same_text(raw,"--host-root") { LauncherOption::Host }
    else if same_text(raw,"--tool") { LauncherOption::Tool }
    else if same_text(raw,"--replace") { LauncherOption::Replace }
    else { LauncherOption::Unknown }
}

pub fn allowed_name_byte(b: u8) -> (ok: bool)
    ensures ok == name_byte(b),
{ (48 <= b && b <= 57) || (65 <= b && b <= 90) || (97 <= b && b <= 122)
    || b == 46 || b == 45 || b == 95 }

pub enum HashTool { Sha256sum, Shasum, Missing }
pub fn hash_tool(sha256sum: bool, shasum: bool) -> (out: HashTool)
    ensures (out is Sha256sum) == sha256sum, (out is Shasum) == (!sha256sum && shasum),
        (out is Missing) == (!sha256sum && !shasum),
{
    if sha256sum { HashTool::Sha256sum } else if shasum { HashTool::Shasum } else { HashTool::Missing }
}

pub enum LauncherSource { Directory, Https }
pub fn launcher_source(directory: bool) -> (out: LauncherSource)
    ensures (out is Directory) == directory, (out is Https) == !directory,
{ if directory { LauncherSource::Directory } else { LauncherSource::Https } }

pub fn adopt_arguments(replace: bool, supplied_tools: bool) -> (selection: (bool,bool))
    ensures selection == (replace,!supplied_tools),
{ (replace,!supplied_tools) }

/// Preserve the existing source arguments. Append replacement before the
/// ordered --tool loop and select defaults only for an empty selection.
pub fn adoption_commands(replace: bool, explicit: bool) -> (ops: &'static str)
    ensures ops@ == if replace {
        if explicit { "set -- \"$@\" --replace"@ }
        else { "set -- \"$@\" --replace; tools=$default_tools"@ }
    } else if explicit { ":"@ } else { "tools=$default_tools"@ },
{
    match adopt_arguments(replace, explicit) {
        (true, true) => "set -- \"$@\" --replace; tools=$default_tools",
        (true, false) => "set -- \"$@\" --replace",
        (false, true) => "tools=$default_tools",
        (false, false) => ":",
    }
}

#[derive(Clone,Copy)]
pub enum IntegrityStep { Regular, Size, Digest }
pub fn integrity_steps() -> (checks: [IntegrityStep;3])
    ensures checks[0] is Regular, checks[1] is Size, checks[2] is Digest,
{ [IntegrityStep::Regular,IntegrityStep::Size,IntegrityStep::Digest] }

/// The installer classifies raw argv words and its two previously-seen flags.
#[derive(Clone, Copy)]
pub enum LauncherOption { Host, Tool, Replace, Unknown }
#[derive(Clone, Copy)]
pub enum LauncherValue { Missing, Name, Other }
pub enum LauncherAction {
    SetHost, AddTool, SetReplace, MissingHost, DuplicateHost, InstallTool,
    MissingTool, InvalidTool, InstallReplace, DuplicateReplace, Unknown,
}

/// This decision is evaluated by the release producer for every reachable shell
/// observation. Unknown arguments and missing operands fail before any IO.
pub fn launcher_action(adopt: bool, option: LauncherOption, seen: bool, value: LauncherValue)
    -> (out: LauncherAction)
    ensures
        match option {
            LauncherOption::Host => if value == LauncherValue::Missing { out == LauncherAction::MissingHost }
                else if seen { out == LauncherAction::DuplicateHost } else { out == LauncherAction::SetHost },
            LauncherOption::Tool => if !adopt { out == LauncherAction::InstallTool }
                else { match value { LauncherValue::Missing => out == LauncherAction::MissingTool,
                    LauncherValue::Name => out == LauncherAction::AddTool,
                    LauncherValue::Other => out == LauncherAction::InvalidTool } },
            LauncherOption::Replace => if !adopt { out == LauncherAction::InstallReplace }
                else if seen { out == LauncherAction::DuplicateReplace } else { out == LauncherAction::SetReplace },
            LauncherOption::Unknown => out == LauncherAction::Unknown,
        },
{
    use LauncherAction::*;
    match option {
        LauncherOption::Host => match value {
            LauncherValue::Missing => MissingHost,
            _ if seen => DuplicateHost,
            _ => SetHost,
        },
        LauncherOption::Tool if !adopt => InstallTool,
        LauncherOption::Tool => match value {
            LauncherValue::Missing => MissingTool,
            LauncherValue::Name => AddTool,
            LauncherValue::Other => InvalidTool,
        },
        LauncherOption::Replace if !adopt => InstallReplace,
        LauncherOption::Replace if seen => DuplicateReplace,
        LauncherOption::Replace => SetReplace,
        LauncherOption::Unknown => Unknown,
    }
}

/// Membership in a validated platform manifest and the local map being constructed.
pub trait SelectionIndex {
    spec fn available(&self) -> Set<Seq<char>>;
    spec fn destinations(&self) -> Map<Seq<char>, Seq<char>>;

    /// Insert the prefixed name, returning the BTreeMap's original occupancy.
    fn insert(&mut self, name: &String, prefix: &str) -> (occupied: bool)
        ensures
            occupied == old(self).destinations().contains_key(name@),
            final(self).destinations() == old(self).destinations().insert(name@, prefix@ + name@),
            final(self).available() == old(self).available();

    fn contains(&self, name: &String) -> (known: bool)
        ensures known == self.available().contains(name@);
}

pub enum SelectionError {
    Duplicate,
    Unknown(usize),
}

pub open spec fn different_names(names: Seq<String>, n: int) -> bool {
    forall|i: int, j: int| 0 <= i < j < n ==> names[i]@ != names[j]@
}

pub open spec fn exact_selection(names: Seq<String>, n: int, chosen: Map<Seq<char>, Seq<char>>) -> bool {
    &&& forall|k: Seq<char>| chosen.contains_key(k) <==> exists|i: int| 0 <= i < n && (#[trigger] names[i])@ == k
    &&& forall|i: int| 0 <= i < n ==> chosen[(#[trigger] names[i])@] == ".chrono-harness/bin/"@ + names[i]@
}

pub open spec fn selection_outcome(names: Seq<String>, available: Set<Seq<char>>,
    destinations: Map<Seq<char>, Seq<char>>, out: Result<(), SelectionError>) -> bool {
    match out {
            Err(SelectionError::Duplicate) => !different_names(names, names.len() as int),
            Err(SelectionError::Unknown(i)) => {
                &&& different_names(names, names.len() as int)
                &&& i < names.len() && !available.contains(names[i as int]@)
                &&& forall|j: int| 0 <= j < i ==> available.contains((#[trigger] names[j])@)
            },
            Ok(()) => {
                &&& different_names(names, names.len() as int)
                &&& exact_selection(names, names.len() as int, destinations)
                &&& forall|j: int| 0 <= j < names.len() ==> available.contains((#[trigger] names[j])@)
            },
        }
}

pub fn select_members<T: SelectionIndex>(names: &[String], index: &mut T) -> (out: Result<(), SelectionError>)
    requires old(index).destinations() == Map::<Seq<char>, Seq<char>>::empty(),
    ensures
        final(index).available() == old(index).available(),
        selection_outcome(names@, old(index).available(), final(index).destinations(), out),
{
    let mut i = 0;
    while i < names.len()
        invariant
            i <= names.len(),
            index.available() == old(index).available(),
            different_names(names@, i as int),
            exact_selection(names@, i as int, index.destinations()),
        decreases names.len() - i,
    {
        let ghost before = index.destinations();
        if index.insert(&names[i], ".chrono-harness/bin/") {
            proof {
                let j = choose|j: int| 0 <= j < i && (#[trigger] names@[j])@ == names@[i as int]@;
                assert(names@[j]@ == names@[i as int]@);
            }
            return Err(SelectionError::Duplicate);
        }
        proof {
            assert forall|k: Seq<char>| index.destinations().contains_key(k) <==>
                exists|j: int| 0 <= j < i + 1 && (#[trigger] names@[j])@ == k by {
                if k == names@[i as int]@ { assert(i < i + 1); }
            }
        }
        i += 1;
    }
    i = 0;
    while i < names.len()
        invariant
            i <= names.len(), index.available() == old(index).available(),
            different_names(names@, names.len() as int),
            exact_selection(names@, names.len() as int, index.destinations()),
            forall|j: int| 0 <= j < i ==> index.available().contains((#[trigger] names@[j])@),
        decreases names.len() - i,
    {
        if !index.contains(&names[i]) { return Err(SelectionError::Unknown(i)); }
        i += 1;
    }
    Ok(())
}

pub open spec fn hex_digit(b: u8) -> bool {
    48 <= b <= 57 || 97 <= b <= 102
}

pub open spec fn name_byte(b: u8) -> bool {
    48 <= b <= 57 || 65 <= b <= 90 || 97 <= b <= 122 || b == 46 || b == 45 || b == 95
}

pub open spec fn release_name(s: Seq<u8>) -> bool {
    s.len() > 0 && !(s.len() == 1 && s[0] == 46)
        && !(s.len() == 2 && s[0] == 46 && s[1] == 46)
        && forall|i: int| 0 <= i < s.len() ==> name_byte(#[trigger] s[i])
}

pub fn valid_name(s: &[u8]) -> (valid: bool)
    ensures valid == release_name(s@),
{
    if s.is_empty() || (s.len() == 1 && s[0] == 46)
        || (s.len() == 2 && s[0] == 46 && s[1] == 46) {
        return false;
    }
    let mut i = 0;
    while i < s.len()
        invariant
            i <= s.len(),
            forall|j: int| 0 <= j < i ==> name_byte(#[trigger] s[j]),
        decreases s.len() - i,
    {
        let b = s[i];
        if !allowed_name_byte(b) { return false; }
        i += 1;
    }
    true
}

pub fn valid_hex(s: &[u8], length: usize) -> (valid: bool)
    ensures valid == (s@.len() == length
        && forall|i: int| 0 <= i < s.len() ==> hex_digit(#[trigger] s[i])),
{
    if s.len() != length { return false; }
    let mut i = 0;
    while i < s.len()
        invariant
            i <= s.len(),
            forall|j: int| 0 <= j < i ==> hex_digit(#[trigger] s[j]),
        decreases s.len() - i,
    {
        let b = s[i];
        if !((48 <= b && b <= 57) || (97 <= b && b <= 102)) { return false; }
        i += 1;
    }
    true
}

pub fn valid_asset_identity(digest: &[u8], size: u64) -> (valid: bool)
    ensures valid == (size > 0 && digest.len() == 64
        && forall|i: int| 0 <= i < digest.len() ==> hex_digit(#[trigger] digest[i])),
{
    size > 0 && valid_hex(digest, 64)
}

/// A failed check returns exactly the diagnostic produced for that observation.
pub fn require<E,F>(accepted: bool, error:F) -> (out: Result<(),E>)
    where F: FnOnce() -> E,
    requires error.requires(()),
    ensures if accepted { out == Ok::<(),E>(()) }
        else { out matches Err(e) && error.ensures((),e) },
{
    if accepted { Ok(()) } else { Err(error()) }
}

/// Both the path before opening and the open handle must denote regular files.
pub fn regular_file(regular: bool) -> (out: Result<(), &'static str>)
    ensures if regular { out == Ok::<(),&str>(()) }
        else { out matches Err(e) && e@ == "not a regular input file"@ },
{
    if regular { Ok(()) } else { Err("not a regular input file") }
}

pub fn declared_name(raw: &[u8]) -> (out: Result<(), &'static str>)
    ensures if release_name(raw@) { out == Ok::<(),&str>(()) }
        else { out matches Err(e) && e@ == "invalid release name"@ },
{
    if valid_name(raw) { Ok(()) } else { Err("invalid release name") }
}

pub fn checked_identity(expected: &String, size: u64, seen: &String, bytes: u64)
    -> (out: Result<(), &'static str>)
    ensures if expected@ == seen@ && size == bytes { out == Ok::<(),&str>(()) }
        else { out matches Err(e) && e@ == "integrity mismatch"@ },
{
    if matches_observed_asset(expected, size, seen, bytes) { Ok(()) } else { Err("integrity mismatch") }
}

pub enum AssetFault { Name, Identity }

/// An invalid name is reported before the declared payload is inspected.
pub fn admit_asset(file: &[u8], digest: &[u8], size: u64) -> (result: Result<(),AssetFault>)
    ensures ({
        let identity = size > 0 && digest.len() == 64
            && forall|i: int| 0 <= i < digest.len() ==> hex_digit(#[trigger] digest[i]);
        if !release_name(file@) { result == Err::<(),AssetFault>(AssetFault::Name) }
        else if !identity { result == Err::<(),AssetFault>(AssetFault::Identity) }
        else { result == Ok::<(),AssetFault>(()) }
    }),
{
    if !valid_name(file) { return Err(AssetFault::Name); }
    if !valid_asset_identity(digest, size) { return Err(AssetFault::Identity); }
    Ok(())
}

/// The first platform fixes the ordered member list for the rest of this manifest.
pub fn check_members<'a>(missing: bool, prior: Option<Vec<&'a String>>, names: Vec<&'a String>)
    -> (result: Result<Vec<&'a String>, &'static str>)
    ensures if missing {
        result matches Err(e) && e@ == "release has no installer"@
    } else {
        match prior {
            None => result == Ok::<Vec<&String>,&str>(names),
            Some(first) => if first.len() == names.len()
                && (forall|i:int| 0 <= i < first.len() ==> (#[trigger] first[i])@ == names[i]@)
            { result == Ok::<Vec<&String>,&str>(first) }
            else { result matches Err(e) && e@ == "platform release members differ"@ },
        }
    },
{
    if missing { return Err("release has no installer"); }
    match prior {
        Some(first) => {
            if !same_platform_members(&first, &names) { return Err("platform release members differ"); }
            Ok(first)
        }
        None => Ok(names),
    }
}

/// The launcher's early metadata check and its subsequent read use the same bound.
pub fn matches_length(declared:u64, observed:u64) -> (ok:bool)
    ensures ok == (declared == observed),
{ declared == observed }

/// Compare the declared asset with the digest and byte count from the same read.
pub fn matches_observed_asset(
    declared_digest: &String, declared_size: u64, observed_digest: &String, observed_size: u64,
) -> (matches: bool)
    ensures matches == (declared_digest@ == observed_digest@ && declared_size == observed_size),
{
    matches_length(declared_size,observed_size) && declared_digest.eq(observed_digest)
}

#[derive(Clone, Copy)]
pub struct InstallerIdentity<'a> {
    pub file: &'a String,
    pub digest: &'a String,
    pub size: u64,
}

pub enum InstallError { Version, Platform, Installer }

/// Return the selected platform's original member table only after matching the adopted installer.
pub fn admit_install_platform<T>(
    locked_version: &String,
    release_version: &String,
    locked: InstallerIdentity,
    platform: Option<(T, Option<InstallerIdentity>)>,
) -> (out: Result<T, InstallError>)
    ensures
        match platform {
            _ if locked_version@ != release_version@ => out matches Err(InstallError::Version),
            None => out matches Err(InstallError::Platform),
            Some((_, None)) => out matches Err(InstallError::Installer),
            Some((members, Some(asset))) =>
                if locked.file@ == asset.file@ && locked.digest@ == asset.digest@ && locked.size == asset.size {
                    out == Ok::<T, InstallError>(members)
                } else {
                    out matches Err(InstallError::Installer)
                },
        },
{
    if !locked_version.eq(release_version) { return Err(InstallError::Version); }
    let Some((members, installer)) = platform else { return Err(InstallError::Platform); };
    let Some(asset) = installer else { return Err(InstallError::Installer); };
    if !locked.file.eq(asset.file) || !matches_observed_asset(locked.digest, locked.size, asset.digest, asset.size) {
        return Err(InstallError::Installer);
    }
    Ok(members)
}

/// Each platform supplies the names from its manifest in BTreeMap key order.
pub fn same_platform_members(first: &[&String], next: &[&String]) -> (same: bool)
    ensures same == (first.len() == next.len()
        && forall|i: int| 0 <= i < first.len() ==> (#[trigger] first[i])@ == next[i]@),
{
    if first.len() != next.len() { return false; }
    let mut i = 0;
    while i < first.len()
        invariant
            first.len() == next.len(), i <= first.len(),
            forall|j: int| 0 <= j < i ==> (#[trigger] first[j])@ == next[j]@,
        decreases first.len() - i,
    {
        if !first[i].eq(next[i]) { return false; }
        i += 1;
    }
    true
}

/// A repeated platform cannot add or replace members already in this assembly.
pub fn platform_available<K: Ord, V>(platforms: &std::collections::BTreeMap<K, V>, platform: &K)
    -> (available: bool)
    requires
        vstd::laws_cmp::obeys_cmp::<K>(),
        vstd::std_specs::btree::btree_map_inv(platforms),
    ensures
        vstd::std_specs::btree::btree_map_contains_key_ensures(platforms, platform, !available),
        vstd::laws_cmp::obeys_cmp_concrete_eq::<K>()
            ==> available == !platforms@.contains_key(*platform),
{
    broadcast use vstd::std_specs::btree::lemma_btree_map_contains_key_ensures_if_obeys_cmp_concrete_eq;
    !platforms.contains_key(platform)
}

/// Compare by the map's ordering, not allocation identity. Return an occupied
/// key for the diagnostic. Only a successfully staged table enters the map.
pub fn accept_platform<K: Ord, V, E, F: FnOnce() -> Result<V, E>>(
    platforms: &mut std::collections::BTreeMap<K, V>, key: K, stage: F,
) -> (result: Result<Option<K>, E>)
    requires vstd::laws_cmp::obeys_cmp::<K>(),
        vstd::std_specs::btree::btree_map_inv(old(platforms)), stage.requires(()),
    ensures vstd::std_specs::btree::btree_map_inv(final(platforms)),
        if exists|k:K| #[trigger] old(platforms)@.contains_key(k) && key.cmp_spec(&k) is Equal {
            &&& final(platforms)@ == old(platforms)@
            &&& result == Ok::<Option<K>,E>(Some(key))
        } else {
            match result {
                Err(e) => final(platforms)@ == old(platforms)@ && stage.ensures((), Err(e)),
                Ok(Some(_)) => false,
                Ok(None) => exists|v:V| #[trigger] stage.ensures((), Ok(v))
                    && final(platforms)@ == old(platforms)@.insert(key, v),
            }
        },
{
    if !platform_available(platforms, &key) {
        return Ok(Some(key));
    }
    let staged = stage();
    assert(stage.ensures((), staged));
    let members = staged?;
    platforms.insert(key, members);
    Ok(None)
}

pub enum PublicationStep<A, E> {
    Manifest(Result<A, E>),
    Launcher(Result<A, E>),
    Rename(Result<(), E>),
}

/// Operation results are supplied by the filesystem adapter. Each call appends
/// its own result, including an error when the write, inspection or rename fails.
pub trait Publication<A, E> {
    spec fn steps(&self) -> Seq<PublicationStep<A, E>>;

    fn manifest(&mut self) -> (result: Result<A, E>)
        ensures final(self).steps() == old(self).steps().push(PublicationStep::<A, E>::Manifest(result));
    fn launcher(&mut self) -> (result: Result<A, E>)
        ensures final(self).steps() == old(self).steps().push(PublicationStep::<A, E>::Launcher(result));
    fn rename(&mut self) -> (result: Result<(), E>)
        ensures final(self).steps() == old(self).steps().push(PublicationStep::<A, E>::Rename(result));
}

/// An assembly becomes visible only after both staged outputs are complete.
pub fn publish_assembly<A, E, P: Publication<A, E>>(output: &mut P) -> (result: Result<(A, A), E>)
    ensures ({
        let start = old(output).steps().len() as int;
        let steps = final(output).steps();
        match result {
            Ok((manifest, launcher)) => {
                &&& steps.len() == start + 3
                &&& steps[start] == PublicationStep::<A, E>::Manifest(Ok(manifest))
                &&& steps[start+1] == PublicationStep::<A, E>::Launcher(Ok(launcher))
                &&& (steps[start+2] matches PublicationStep::Rename(Ok(_)))
            },
            Err(error) => {
                ||| steps.len() == start + 1 && steps[start] == PublicationStep::<A, E>::Manifest(Err(error))
                ||| steps.len() == start + 2 && (steps[start] matches PublicationStep::Manifest(Ok(_)))
                    && steps[start+1] == PublicationStep::<A, E>::Launcher(Err(error))
                ||| steps.len() == start + 3 && (steps[start] matches PublicationStep::Manifest(Ok(_)))
                    && (steps[start+1] matches PublicationStep::Launcher(Ok(_)))
                    && steps[start+2] == PublicationStep::<A, E>::Rename(Err(error))
            },
        }
    }),
{
    let manifest = output.manifest()?;
    let launcher = output.launcher()?;
    output.rename()?;
    Ok((manifest, launcher))
}

/// The three manifest fields that must match across a release's platforms.
#[derive(Clone, Copy)]
pub struct AssemblySource<'a> {
    pub version: &'a String,
    pub commit: &'a String,
    pub tree: &'a String,
}

pub enum AssemblyError { PromotionVersion, DifferentSource }

pub fn admit_assembly_source(
    requested: Option<&String>, first: Option<AssemblySource>, input: AssemblySource,
) -> (out: Result<(), AssemblyError>)
    ensures
        match requested {
            Some(version) => (out matches Err(AssemblyError::PromotionVersion)) == (version@ != input.version@),
            None => !(out matches Err(AssemblyError::PromotionVersion)),
        },
        !(out matches Err(AssemblyError::PromotionVersion)) ==> match first {
            None => out.is_ok(),
            Some(source) => out.is_ok() == (
                source.version@ == input.version@ && source.commit@ == input.commit@ && source.tree@ == input.tree@
            ),
        },
{
    if let Some(version) = requested {
        if !version.eq(input.version) { return Err(AssemblyError::PromotionVersion); }
    }
    if let Some(source) = first {
        if !source.version.eq(input.version) || !source.commit.eq(input.commit) || !source.tree.eq(input.tree) {
            return Err(AssemblyError::DifferentSource);
        }
    }
    Ok(())
}

pub open spec fn member_byte(b: u8) -> bool {
    b != 0 && b != 13 && b != 10 && b != 92
}

pub open spec fn member_text(s: Seq<u8>) -> bool {
    s.len() > 0 && forall|i: int| 0 <= i < s.len() ==> member_byte(#[trigger] s[i])
}

fn valid_member_text(s: &[u8]) -> (valid: bool)
    ensures valid == member_text(s@),
{
    if s.is_empty() { return false; }
    let mut i = 0;
    while i < s.len()
        invariant i <= s.len(), forall|j: int| 0 <= j < i ==> member_byte(#[trigger] s[j]),
        decreases s.len() - i,
    {
        let b = s[i];
        if b == 0 || b == 13 || b == 10 || b == 92 { return false; }
        i += 1;
    }
    true
}

/// One Rust component and, for a normal component, the OS observation at its prefix.
pub enum Observation<E> {
    InvalidComponent,
    Present,
    Missing,
    Symlink,
    Io(E),
}

pub enum MemberError<E> {
    InvalidPath,
    Symlink,
    Io(E),
}

pub trait MemberSource<E> {
    spec fn pending(&self) -> Seq<Observation<E>>;

    fn next(&mut self) -> (obs: Option<Observation<E>>)
        ensures
            old(self).pending().len() == 0 ==> obs == None::<Observation<E>> && final(self).pending() == old(self).pending(),
            old(self).pending().len() > 0 ==> obs == Some(old(self).pending().first())
                && final(self).pending() == old(self).pending().drop_first();
}

pub open spec fn first_error<E>(steps: Seq<Observation<E>>) -> Result<(), MemberError<E>>
    decreases steps.len(),
{
    if steps.len() == 0 { Ok(()) } else {
        match steps.first() {
            Observation::InvalidComponent => Err(MemberError::InvalidPath),
            Observation::Symlink => Err(MemberError::Symlink),
            Observation::Io(e) => Err(MemberError::Io(e)),
            Observation::Present | Observation::Missing => first_error(steps.drop_first()),
        }
    }
}

pub fn check_member<E, S: MemberSource<E>>(text: &[u8], source: &mut S) -> (out: Result<(), MemberError<E>>)
    ensures
        member_text(text@) ==> out == first_error(old(source).pending()),
        !member_text(text@) ==> out == Result::<(), MemberError<E>>::Err(MemberError::InvalidPath) && final(source).pending() == old(source).pending(),
{
    if !valid_member_text(text) { return Err(MemberError::InvalidPath); }
    loop
        invariant member_text(text@), first_error(source.pending()) == first_error(old(source).pending()),
        decreases source.pending().len(),
    {
        match source.next() {
            None => return Ok(()),
            Some(Observation::InvalidComponent) => return Err(MemberError::InvalidPath),
            Some(Observation::Symlink) => return Err(MemberError::Symlink),
            Some(Observation::Io(e)) => return Err(MemberError::Io(e)),
            Some(Observation::Missing) | Some(Observation::Present) => (),
        }
    }
}
}
