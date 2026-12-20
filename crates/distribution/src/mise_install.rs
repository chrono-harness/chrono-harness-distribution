//! Installation of independent mise HTTP tools selected by a host.
#![allow(unexpected_cfgs)]
#[cfg(not(verus_keep_ghost))]
use verus_builtin_macros::verus;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::{
    hex_digit as component_hex_digit, release_name as spec_component_name,
    valid_hex as component_hex, valid_name as component_name,
};
#[cfg(not(verus_keep_ghost))]
use crate::asset_identity::{valid_hex as component_hex, valid_name as component_name};

verus! {
/// The first three components are decimal. The fourth state admits
/// dot-separated, nonempty prerelease components, including internal hyphens.
pub open spec fn tag_step(state: Option<(u8,bool)>, b: u8) -> Option<(u8,bool)> {
    match state {
        None => None,
        Some((part,filled)) =>
            if 48 <= b <= 57 || part == 3 && (65 <= b <= 90 || 97 <= b <= 122 || b == 45) {
                Some((part,true))
            } else if filled && b == 46 && part < 2 {
                Some(((part + 1) as u8,false))
            } else if filled && (part == 2 && b == 45 || part == 3 && b == 46) {
                Some((3u8,false))
            } else { None },
    }
}

pub open spec fn tag_prefix(bytes: Seq<u8>) -> Option<(u8,bool)>
    decreases bytes.len(),
{
    if bytes.len() == 0 { None }
    else if bytes.len() == 1 {
        if bytes[0] == 118 { Some((0u8,false)) } else { None }
    } else {
        tag_step(tag_prefix(bytes.drop_last()),bytes.last())
    }
}

pub fn exact_tag(value: &[u8]) -> (valid: bool)
    ensures valid == (tag_prefix(value@) == Some((2u8,true)) || tag_prefix(value@) == Some((3u8,true))),
{
    if value.is_empty() { return false; }
    let mut i = 1usize;
    let mut state = if value[0] == 118 { Some((0u8,false)) } else { None };
    while i < value.len()
        invariant 1 <= i <= value.len(), state == tag_prefix(value@.take(i as int)),
        decreases value.len() - i,
    {
        let b = value[i];
        proof {
            let next = value@.take(i + 1);
            assert(next.drop_last() =~= value@.take(i as int));
            assert(next.last() == b);
            assert(tag_prefix(next) == tag_step(state,b));
        }
        state = match state {
            None => None,
            Some((part,filled)) => {
                let digit = 48 <= b && b <= 57;
                let letter = (65 <= b && b <= 90) || (97 <= b && b <= 122);
                if digit || part == 3 && (letter || b == 45) {
                    Some((part,true))
                } else if filled && b == 46 && part < 2 {
                    Some((part + 1,false))
                } else if filled && (part == 2 && b == 45 || part == 3 && b == 46) {
                    Some((3,false))
                } else { None }
            }
        };
        i += 1;
    }
    assert(value@.take(i as int) =~= value@);
    matches!(state, Some((2,true)) | Some((3,true)))
}

#[derive(Debug)]
pub struct Failure {
    pub status: u8,
    pub message: Option<String>,
}

pub fn diagnostic(message: String) -> (out: Failure)
    ensures out.status == 1, out.message == Some(message),
{
    Failure { status: 1, message: Some(message) }
}

pub fn require_registered(names: Vec<String>) -> (out: Result<Vec<String>,Failure>)
    ensures if names.len() == 0 {
        out matches Err(e) && e.status == 4 && e.message is None
    } else { out == Ok::<Vec<String>,Failure>(names) },
{
    if names.is_empty() { Err(Failure {status: 4, message: None}) } else { Ok(names) }
}

pub fn result_status(interrupted: bool, status: u8) -> (out: Result<(),Failure>)
    ensures if !interrupted && status == 0 { out == Ok::<(),Failure>(()) }
        else { out matches Err(e) && e.message is None && e.status == if interrupted {1u8} else {status} },
{
    let status = interrupted_status(interrupted, status);
    if status == 0 { Ok(()) } else { Err(Failure {status, message: None}) }
}

pub fn process_code(code: Option<i32>, signal: Option<i32>) -> (out: u8)
    ensures ({
        let raw = match code {
            Some(value) => value as int,
            None => 128 + match signal { Some(s) => s as int, None => 1int },
        };
        out == if 0 <= raw <= 255 { raw as u8 } else { 1u8 }
    }),
{
    let raw = match code {
        Some(value) => value as i64,
        None => 128i64 + match signal { Some(s) => s as i64, None => 1i64 },
    };
    if raw < 0 || raw > 255 { 1 } else { raw as u8 }
}

pub struct InstallRequest<'a> {
    pub host: &'a str,
    pub request_root: &'a str,
    pub member: &'a str,
}

/// Ordered observations of the files the original shell opened before installation.
pub trait StartupFiles<E> {
    spec fn remaining(&self) -> Seq<Result<(), E>>;
    fn next(&mut self) -> (result: Option<Result<(), E>>)
        ensures
            old(self).remaining().len() == 0 ==> result == None::<Result<(), E>>
                && final(self).remaining() == old(self).remaining(),
            old(self).remaining().len() > 0 ==> result == Some(old(self).remaining().first())
                && final(self).remaining() == old(self).remaining().drop_first();
}

pub open spec fn first_startup_error<E>(files: Seq<Result<(), E>>) -> Result<(), E>
    decreases files.len(),
{
    if files.len() == 0 { Ok(()) } else {
        match files.first() {
            Ok(()) => first_startup_error(files.drop_first()),
            Err(e) => Err(e),
        }
    }
}

pub fn check_startup_files<E, S: StartupFiles<E>>(files: &mut S) -> (result: Result<(), E>)
    ensures result == first_startup_error(old(files).remaining()),
{
    loop
        invariant first_startup_error(files.remaining()) == first_startup_error(old(files).remaining()),
        decreases files.remaining().len(),
    {
        match files.next() {
            Some(Ok(())) => (),
            Some(Err(error)) => return Err(error),
            None => return Ok(()),
        }
    }
}

pub fn source_open_status(macos: bool) -> (status: u8)
    ensures status == if macos { 1u8 } else { 2u8 },
{
    if macos { 1 } else { 2 }
}

/// The four-argument form locates both files and installation state in the host.
/// A packaged caller supplies a separate root for the request member only.
pub fn install_request<'a>(args: &'a [String]) -> (request: Option<InstallRequest<'a>>)
    ensures
        request.is_some() == (args.len() >= 4 && args[0]@ == "--host-root"@ && (
            (args.len() == 4 && args[2]@ == "--request"@) ||
            (args.len() == 6 && args[2]@ == "--request-root"@ && args[4]@ == "--request"@))),
        request.is_some() ==> {
            let r = request.unwrap();
            &&& r.host@ == args[1]@
            &&& r.request_root@ == if args.len() == 4 { args[1]@ } else { args[3]@ }
            &&& r.member@ == if args.len() == 4 { args[3]@ } else { args[5]@ }
        },
{
    #[cfg(verus_keep_ghost)]
    use super::same_text;
    #[cfg(not(verus_keep_ghost))]
    use crate::asset_identity::same_text;
    if args.len() < 4 || !same_text(args[0].as_str(), "--host-root") {
        return None;
    }
    let host = args[1].as_str();
    if args.len() == 4 && same_text(args[2].as_str(), "--request") {
        Some(InstallRequest { host, request_root: host, member: args[3].as_str() })
    } else if args.len() == 6 && same_text(args[2].as_str(), "--request-root")
        && same_text(args[4].as_str(), "--request") {
        Some(InstallRequest { host, request_root: args[3].as_str(), member: args[5].as_str() })
    } else {
        None
    }
}

#[derive(Clone,Copy,Debug)]
pub enum ActionPlatform { LinuxX64, LinuxArm64, MacArm64, Unsupported }

pub fn action_platform(os: &str, arch: &str) -> (selected: ActionPlatform)
    ensures selected == if os@ == "Linux"@ && arch@ == "X64"@ { ActionPlatform::LinuxX64 }
        else if os@ == "Linux"@ && arch@ == "ARM64"@ { ActionPlatform::LinuxArm64 }
        else if os@ == "macOS"@ && arch@ == "ARM64"@ { ActionPlatform::MacArm64 }
        else { ActionPlatform::Unsupported },
{
    #[cfg(verus_keep_ghost)]
    use super::same_text;
    #[cfg(not(verus_keep_ghost))]
    use crate::asset_identity::same_text;
    proof {reveal_strlit("Linux");reveal_strlit("macOS");reveal_strlit("X64");reveal_strlit("ARM64");}
    if same_text(os,"Linux") && same_text(arch,"X64") {ActionPlatform::LinuxX64}
    else if same_text(os,"Linux") && same_text(arch,"ARM64") {ActionPlatform::LinuxArm64}
    else if same_text(os,"macOS") && same_text(arch,"ARM64") {ActionPlatform::MacArm64}
    else {ActionPlatform::Unsupported}
}

/// Accept only a literal step identifier and a fully pinned Git commit.
pub fn fixed_component_identity(id: &[u8], oid: &[u8]) -> (accepted: bool)
    ensures accepted == (spec_component_name(id@) && oid.len() == 40
        && forall|i: int| 0 <= i < oid.len() ==> component_hex_digit(#[trigger] oid[i])),
{
    component_name(id) && component_hex(oid, 40)
}

/// Bind a historical dependency to the positive repository IDs in the workflow's registry.
pub fn locked_component_repository(owner: u64, repo: u64, expected_owner: u64, expected_repo: u64) -> (ok: bool)
    ensures ok == (owner > 0 && repo > 0 && owner == expected_owner && repo == expected_repo),
{
    owner > 0 && repo > 0 && owner == expected_owner && repo == expected_repo
}

/// Environment files consume each binding as one line with a single variable name.
pub fn component_environment_bytes(name: &[u8]) -> (accepted: bool)
    ensures accepted == (forall|j: int| 0 <= j < name.len() ==>
        (65 <= #[trigger] name[j] <= 90 || 48 <= name[j] <= 57 || name[j] == 95)),
{
    let mut i = 0;
    while i < name.len()
        invariant i <= name.len(), forall|j:int| 0 <= j < i ==>
            (65 <= #[trigger] name[j] <= 90 || 48 <= name[j] <= 57 || name[j] == 95),
        decreases name.len()-i,
    {
        let b = name[i];
        if !((65<=b && b<=90) || (48<=b && b<=57) || b==95) {return false;}
        i+=1;
    }
    true
}

pub fn action_output(selected_executable: bool, add_to_path: bool) -> (writes: (bool,bool))
    ensures writes.0 == (selected_executable && add_to_path), writes.1 == selected_executable,
{ (selected_executable && add_to_path,selected_executable) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step { Resolve, Install, Verify, PublishSelection, BindPrograms }

pub fn steps() -> (ordered: [Step; 5])
    ensures ordered@ == seq![Step::Resolve, Step::Install, Step::Verify, Step::PublishSelection, Step::BindPrograms],
{
    [Step::Resolve, Step::Install, Step::Verify, Step::PublishSelection, Step::BindPrograms]
}

#[derive(Debug, PartialEq, Eq)]
pub enum Recipe { Disabled, Pinned, FixedCi, Resolve }

pub fn recipe(disabled: bool, pinned: bool, fixed: bool, overridden: bool) -> (r: Recipe)
    ensures r == if disabled {Recipe::Disabled} else if pinned {Recipe::Pinned}
        else if fixed && !overridden {Recipe::FixedCi} else {Recipe::Resolve},
{
    if disabled { Recipe::Disabled } else if pinned { Recipe::Pinned }
    else if fixed && !overridden { Recipe::FixedCi } else { Recipe::Resolve }
}

/// Explicit channel requests still consult upstream, including an explicit tag.
pub fn may_reuse_exact(overridden: bool, overlay: bool, exact: bool) -> (ok: bool)
    ensures ok == (!overridden && !overlay && exact),
{ !overridden && !overlay && exact }

pub fn receipt_inputs_match(pins: &str, request: &str, live_pins: &str, live_request: &str) -> (ok: bool)
    ensures ok == (pins@ == live_pins@ && request@ == live_request@),
{ pins == live_pins && request == live_request }

pub fn exact_tool(name: &str, bin: &str, selected: &str, version: &str) -> (ok: bool)
    ensures ok == (name@ == bin@ && selected@ == version@),
{ name == bin && selected == version }

pub fn same_release_asset(url: &str, expected: &str, digest: &[u8]) -> (ok: bool)
    ensures ok == (url@ == expected@ && digest.len() == 64
        && forall |i:int| 0 <= i < digest.len() ==> component_hex_digit(#[trigger] digest[i])),
{
    url == expected && component_hex(digest, 64)
}

/// Choose the only point at which the host's registered programs are read.
pub fn read_registry(enabled: bool, after_publish: bool, published: bool) -> (read: bool)
    ensures read == (enabled && after_publish == published),
{ enabled && after_publish == published }

#[derive(Clone, Copy)]
pub enum PageState { Next, Done, Invalid }

pub fn page_state(value: &str) -> (state: PageState)
    ensures state == if value@ == "next"@ { PageState::Next }
        else if value@ == "done"@ { PageState::Done } else { PageState::Invalid },
{
    #[cfg(verus_keep_ghost)] use super::same_text;
    #[cfg(not(verus_keep_ghost))] use crate::asset_identity::same_text;
    proof { reveal_strlit("next"); reveal_strlit("done"); }
    if same_text(value, "next") { PageState::Next }
    else if same_text(value, "done") { PageState::Done } else { PageState::Invalid }
}

pub fn install_platform(system: &str, machine: &str) -> (platform: ActionPlatform)
    ensures platform == if system@ == "Linux"@ && machine@ == "x86_64"@ { ActionPlatform::LinuxX64 }
        else if system@ == "Darwin"@ && machine@ == "arm64"@ { ActionPlatform::MacArm64 }
        else { ActionPlatform::Unsupported },
{
    #[cfg(verus_keep_ghost)] use super::same_text;
    #[cfg(not(verus_keep_ghost))] use crate::asset_identity::same_text;
    proof {reveal_strlit("Linux");reveal_strlit("x86_64");reveal_strlit("Darwin");reveal_strlit("arm64");}
    if same_text(system,"Linux") && same_text(machine,"x86_64") { ActionPlatform::LinuxX64 }
    else if same_text(system,"Darwin") && same_text(machine,"arm64") { ActionPlatform::MacArm64 }
    else { ActionPlatform::Unsupported }
}

/// A host that refreshes URLs in a separate sed step must first request plain mise output.
pub fn resolver_flag(refresh_with_sed: bool) -> (flag: &'static str)
    ensures flag@ == if refresh_with_sed { "--mise-tool"@ } else { "--fresh-mise-tool"@ },
{
    if refresh_with_sed { "--mise-tool" } else { "--fresh-mise-tool" }
}

/// Some receipt-producing installations always resolve the requested channels themselves.
pub fn accepts_ci_pins(receipt: bool, override_channel: bool, ignore_ci_pins: bool) -> (accept: bool)
    ensures accept == (receipt && !override_channel && !ignore_ci_pins),
{
    receipt && !override_channel && !ignore_ci_pins
}

/// A shell host can retain its command observations independently of where the
/// resulting selection is published.
pub fn observe_initial_command(host_receipt: bool, declared_site: bool) -> (observe: bool)
    ensures observe == (host_receipt || declared_site),
{
    host_receipt || declared_site
}

/// An overlay or generated receipt records executable paths only for its binding loop.
pub fn record_selected_path(host_receipt: bool, registered: bool, declared: bool) -> (write: bool)
    ensures write == (host_receipt || (registered && declared)),
{
    host_receipt || (registered && declared)
}

/// Preserve the shell's path component rule before reading a selected registry.
pub fn registry_segment(bytes: &[u8]) -> (ok: bool)
    ensures ok == (bytes.len() > 0
        && !(bytes.len() == 1 && bytes[0] == 46)
        && !(bytes.len() == 2 && bytes[0] == 46 && bytes[1] == 46)),
{
    !bytes.is_empty() && !(bytes.len() == 1 && bytes[0] == 46)
        && !(bytes.len() == 2 && bytes[0] == 46 && bytes[1] == 46)
}

/// A trapped signal overrides the subprocess status with the installer's exit code.
pub fn interrupted_status(interrupted: bool, status: u8) -> (code: u8)
    ensures code == if interrupted { 1u8 } else { status },
{
    if interrupted { 1 } else { status }
}

pub fn shell_lookup_status(missing: bool, denied: bool, macos: bool) -> (code: u8)
    ensures code == if missing || (denied && !macos) { 127u8 } else { 1u8 },
{
    if missing || (denied && !macos) { 127 } else { 1 }
}

/// Compare the entire registered command prefix before selecting a binding.
pub fn registered_prefix(program: &[u8], prefix: &[u8]) -> (selected: bool)
    ensures selected == (prefix.len() <= program.len() &&
        forall|i: int| 0 <= i < prefix.len() ==> #[trigger] program@[i] == prefix@[i]),
{
    if prefix.len() > program.len() {
        return false;
    }
    let mut i = 0;
    while i < prefix.len()
        invariant i <= prefix.len() <= program.len(),
            forall|j: int| 0 <= j < i ==> #[trigger] program@[j] == prefix@[j],
        decreases prefix.len() - i,
    {
        if program[i] != prefix[i] {
            assert(program@[i as int] != prefix@[i as int]);
            return false;
        }
        i += 1;
    }
    true
}

/// An absent target is admissible. An existing target must be the declared type
/// and must not be a symlink, including a link whose referent has that type.
pub fn admitted_target(link: bool, present: bool, expected: bool) -> (allowed: bool)
    ensures allowed == (!link && (!present || expected)),
{
    !link && (!present || expected)
}

}

#[cfg(not(verus_keep_ghost))]
pub use native::{run, run_action, run_fixed_components};

#[cfg(not(verus_keep_ghost))]
mod native {
    use super::{
        Failure, Recipe, Step, admitted_target, recipe, registered_prefix, require_registered,
        steps,
    };
    use crate::asset_identity::{self, Transaction};
    use serde::Deserialize;
    use sha2::{Digest, Sha256};
    use std::{
        collections::{BTreeMap, BTreeSet},
        env,
        ffi::OsString,
        fs,
        io::{self, Write},
        os::unix::{fs::symlink, process::ExitStatusExt},
        path::{Path, PathBuf},
        process::{Command, Stdio},
    };
    use tempfile::TempDir;

    type Result<T> = std::result::Result<T, Failure>;

    impl From<String> for Failure {
        // verus-boundary 5907e9bc1f3bb12e81166820ec171306257139a7a63dbe00851a29208d24c249 Adapt Rust From<String> to diagnostic, which supplies the failure status and preserves the text.
        fn from(message: String) -> Self {
            super::diagnostic(message)
        }
    }
    impl From<io::Error> for Failure {
        // verus-boundary ad57e1e31ff7d1ccd96142cc278a87d50c4e6b7276c9977655a54c9a0a5ef3f4 Render the native io::Error for the installer's diagnostic conversion.
        fn from(error: io::Error) -> Self {
            error.to_string().into()
        }
    }
    // verus-boundary c53365c1b49dae2098adc64b1393c6ce77db4b33fe24b0b52911d26a632dd2a1 Convert a native Into<String> diagnostic to the caller's generic error type.
    fn fail<T>(message: impl Into<String>) -> Result<T> {
        Err(message.into().into())
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Plan {
        // The macOS shell reports failures in a sourced function at its definition.
        // The Linux shell reports the same failure at the public entry.
        channel_definition: Option<PathBuf>,
        registry_commands: Option<RegistryCommands>,
        foreign_startup: Option<ForeignStartup>,
        mise_settings_line: Option<u64>,
        registry_line: Option<u64>,
        #[serde(default)]
        command_lines: BTreeMap<String, u64>,
        tools: Vec<Tool>,
        selection: Selection,
        bind_registered: bool,
        #[serde(default)]
        bind_receipt_inputs: bool,
        #[serde(default)]
        ignore_ci_fixed_pins: bool,
        resolver: Resolver,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ForeignStartup {
        installed_request: String,
        sources: Vec<SourceSite>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct SourceSite {
        path: String,
        line: u64,
    }

    struct SourceFiles<'a> {
        host: &'a Path,
        sites: std::slice::Iter<'a, SourceSite>,
    }

    impl super::StartupFiles<Failure> for SourceFiles<'_> {
        // verus-boundary ae3cea1ad4b0e0bc9e78b88177a68e92ca2348fc7dc7068f308adcb541a51299 Read the next startup file observation for check_startup_files.
        fn next(&mut self) -> Option<Result<()>> {
            let site = self.sites.next()?;
            Some(self.open(site))
        }
    }

    impl SourceFiles<'_> {
        fn open(&self, site: &SourceSite) -> Result<()> {
            let path = crate::member_path(self.host, &site.path)?;
            fs::File::open(path).map(drop).map_err(|error| {
                let entry = env::var_os("CHRONO_PUBLIC_SH_ENTRY").unwrap_or_else(|| "sh".into());
                let entry = Path::new(&entry).display();
                let macos = cfg!(target_os = "macos");
                let reason = match (error.kind(), macos) {
                    (io::ErrorKind::NotFound, false) => "No such file".to_owned(),
                    _ => error
                        .to_string()
                        .split(" (os error")
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                };
                let line = site.line;
                let file = &site.path;
                let message = if macos {
                    format!("{entry}: line {line}: ./{file}: {reason}")
                } else {
                    format!("{entry}: {line}: .: cannot open ./{file}: {reason}")
                };
                Failure {
                    status: super::source_open_status(macos),
                    message: Some(message),
                }
            })
        }
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RegistryCommands {
        selector_linux: u64,
        selector_macos: u64,
        programs: u64,
    }

    impl Plan {
        // verus-boundary 12c40388f0cb1e6f3d95763fe1b5df82bc0f2447e47fc647419ba013292beaf7 Observe the deserialized plan mode and command line table for observe_initial_command.
        fn observes_command(&self, name: &str) -> bool {
            super::observe_initial_command(
                self.selection == Selection::HostReceipt,
                self.command_lines.contains_key(name),
            )
        }
    }
    #[derive(Clone, Copy, PartialEq, Deserialize)]
    #[serde(rename_all = "kebab-case")]
    enum Selection {
        Receipt,
        HostReceipt,
        MiseOverlay,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Tool {
        command: String,
        repository: String,
        selector: String,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Resolver {
        #[serde(default)]
        output: RecipeOutput,
        version: String,
        linux_sha256: String,
        macos_sha256: String,
    }

    #[derive(Clone, Copy, Default, Deserialize, PartialEq)]
    #[serde(rename_all = "kebab-case")]
    enum RecipeOutput {
        #[default]
        FreshMiseTool,
        MiseToolWithSed,
    }

    fn validate_channel(value: &str, root: &Path, plan: &Plan) -> Result<()> {
        if matches!(value, "stable" | "preview") {
            return Ok(());
        }
        if value.is_empty()
            || value
                .bytes()
                .any(|b| !b.is_ascii_alphanumeric() && !b".-".contains(&b))
        {
            return fail("Invalid CHRONO_TOOL_CHANNEL.");
        }
        if plan.observes_command("channel") {
            use std::io::Seek;
            let mut input = tempfile::tempfile()?;
            writeln!(input, "{value}")?;
            input.rewind()?;
            let mut grep = Command::new("grep");
            grep.args([
                "-Eq",
                "^v[0-9]+[.][0-9]+[.][0-9]+(-[A-Za-z0-9-]+([.][A-Za-z0-9-]+)*)?$",
            ]);
            if report_error(shell_input(
                root,
                &mut grep,
                plan.command_lines.get("channel").copied(),
                plan.channel_definition.as_deref(),
                false,
                input.into(),
            ))
            .is_ok_and(|out| out.status.success())
            {
                return Ok(());
            }
            return fail("CHRONO_TOOL_CHANNEL expects stable, preview or an exact v tag.");
        }
        if super::exact_tag(value.as_bytes()) {
            Ok(())
        } else {
            fail("CHRONO_TOOL_CHANNEL expects stable, preview or an exact v tag.")
        }
    }

    fn local_recipe(settings: &toml::Value, key: &str, tool: &Tool) -> bool {
        let Some(entry) = settings.get("tools").and_then(|t| t.get(key)) else {
            return false;
        };
        let field = |name: &str| entry.get(name).and_then(toml::Value::as_str);
        let (Some(version), Some(bin), Some(selected)) = (
            field("version"),
            field("bin"),
            tool.selector.strip_prefix('v'),
        ) else {
            return false;
        };
        if !super::exact_tool(&tool.command, bin, selected, version) {
            return false;
        }
        let asset = |platform: &str, machine: &str| {
            let Some(row) = entry.get("platforms").and_then(|p| p.get(platform)) else {
                return false;
            };
            let Some(url) = row.get("url").and_then(toml::Value::as_str) else {
                return false;
            };
            let Some(digest) = row
                .get("checksum")
                .and_then(toml::Value::as_str)
                .and_then(|s| s.strip_prefix("sha256:"))
            else {
                return false;
            };
            let expected = format!(
                "https://github.com/{}/releases/download/{}/{}-{machine}",
                tool.repository, tool.selector, tool.command
            );
            super::same_release_asset(url, &expected, digest.as_bytes())
        };
        asset("linux-x64", "linux-x86_64") && asset("macos-arm64", "macos-aarch64")
    }

    fn validate_path(path: &Path, want_directory: bool) -> Result<()> {
        let (link, present, expected) = match fs::symlink_metadata(path) {
            Ok(metadata) => (
                metadata.file_type().is_symlink(),
                true,
                if want_directory {
                    metadata.is_dir()
                } else {
                    metadata.is_file()
                },
            ),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (false, false, false),
            Err(error) => return Err(error.into()),
        };
        if admitted_target(link, present, expected) {
            return Ok(());
        }
        let role = if want_directory {
            "an installation state directory"
        } else {
            "a regular installation selection"
        };
        fail(format!("Expected {role}: {}", path.display()))
    }
    fn validate_target(root: &Path, mode: Selection) -> Result<()> {
        let legacy = root.join(".config/mise/conf.d/zz-chrono-harness-resolved.toml");
        if mode == Selection::MiseOverlay {
            return validate_path(&legacy, false);
        }
        let config = root.join(".chrono-harness");
        let state = config.join("state");
        let selection = state.join("tool-selection");
        for path in [&config, &state, &selection] {
            validate_path(path, true)?;
        }
        validate_path(&legacy, false)?;
        validate_path(&selection.join("versions.toml"), false)?;
        match fs::read_dir(&selection) {
            Ok(entries) => {
                // POSIX startup visited *, .[!.]* and ..?* in that order.
                use std::os::unix::ffi::OsStrExt;
                let mut first = None;
                for entry in entries {
                    let name = entry?.file_name();
                    if name == "versions.toml" {
                        continue;
                    }
                    let bytes = name.as_bytes();
                    let group = if bytes.starts_with(b"..") {
                        2
                    } else if bytes.starts_with(b".") {
                        1
                    } else {
                        0
                    };
                    let item = (group, name);
                    if first.as_ref().is_none_or(|old| &item < old) {
                        first = Some(item);
                    }
                }
                if let Some((_, name)) = first {
                    return fail(format!(
                        "Unexpected installation data entry: {}",
                        selection.join(name).display()
                    ));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    /// Keep object values in wire order, as well as entries in canonical arrays.
    #[serde_with::serde_as]
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RegisteredTools {
        Array(Vec<serde_json::Value>),
        Object(#[serde_as(as = "serde_with::Map<_, _>")] Vec<(String, serde_json::Value)>),
        Other(serde_json::Value),
    }

    #[derive(Deserialize)]
    struct HostRegistry {
        #[serde(default)]
        tools: Option<RegisteredTools>,
    }

    // verus-boundary 312f9c796adb7bbb99b51632dd94c0d53213cfb2562d25efd39220c378d14139 Name the serde_json value variant for jq-compatible diagnostics.
    fn json_kind(value: &serde_json::Value) -> &'static str {
        use serde_json::Value::*;
        match value {
            Null => "null",
            Bool(_) => "boolean",
            Number(_) => "number",
            String(_) => "string",
            Array(_) => "array",
            Object(_) => "object",
        }
    }

    // verus-boundary 08fbbcca08cc7a50ed518ada6cca3015c685f3173da61d4529997a79dd1263ce Deserialize HostRegistry, retain source line numbers and return the result of require_registered.
    fn registered_programs(source: &str, selected: &str) -> Result<Vec<String>> {
        let registry: HostRegistry = serde_json::from_str(source).map_err(|e| e.to_string())?;
        require_registered(registered_tools(
            registry.tools,
            selected,
            source.trim_end().lines().count(),
        )?)
    }

    fn registered_tools(
        tools: Option<RegisteredTools>,
        selected: &str,
        line: usize,
    ) -> Result<Vec<String>> {
        use serde_json::Value;
        let error = |reason: String| Failure {
            status: 5,
            message: Some(format!("jq: error (at {selected}:{line}): {reason}")),
        };
        let entries = match tools.unwrap_or(RegisteredTools::Other(Value::Null)) {
            RegisteredTools::Array(values) => values,
            RegisteredTools::Object(fields) => fields.into_iter().map(|(_, v)| v).collect(),
            RegisteredTools::Other(value) => {
                return Err(error(format!(
                    "Cannot iterate over {} ({value})",
                    json_kind(&value)
                )));
            }
        };
        let mut names = Vec::new();
        for entry in entries {
            if !entry.is_object() && !entry.is_null() {
                return Err(error(format!(
                    "Cannot index {} with string \"program\"",
                    json_kind(&entry)
                )));
            }
            let program = entry["program"]
                .as_str()
                .ok_or_else(|| error("startswith() requires string inputs".into()))?;
            const BIN_PREFIX: &str = ".chrono-harness/bin/";
            if registered_prefix(program.as_bytes(), BIN_PREFIX.as_bytes()) {
                names.push(program[BIN_PREFIX.len()..].to_owned());
            }
        }
        Ok(names)
    }

    fn native_registry(root: &Path, registry: &str, platform: &str) -> Result<(String, String)> {
        let source = fs::read_to_string(root.join(registry))?;
        let selector: serde_json::Value =
            serde_json::from_str(&source).map_err(|e| e.to_string())?;
        let selected = match selector["schema"].as_str() {
            Some("chrono-git-configs/v1") => selector["platforms"][platform]
                .as_str()
                .filter(|p| !p.is_empty() && !p.bytes().any(|b| b < 32 || b == 127))
                .ok_or_else(|| Failure {
                    status: 5,
                    message: Some(format!("Missing or invalid host config for {platform}")),
                })?,
            Some(s) if s.starts_with("chrono-git-configs/") => {
                return Err(Failure {
                    status: 5,
                    message: Some(format!("Unsupported host config selector: {s}")),
                });
            }
            _ => registry,
        };
        Ok((selected.to_owned(), source))
    }

    // verus-boundary e70d4224c1d5811618dc2a7466c96a6740c756821a08180fcf292191036285a0 Run jq at its original script location and decode its UTF-8 stdout without trailing newlines.
    fn registry_output(root: &Path, args: &[&str], line: u64) -> Result<String> {
        let out = checked_output(shell_output(
            root,
            Command::new("jq").args(args),
            Some(line),
            true,
        )?)?;
        let text = String::from_utf8(out).map_err(|error| error.to_string())?;
        Ok(text.trim_end_matches('\n').to_owned())
    }

    fn programs(
        root: &Path,
        platform: &str,
        commands: Option<&RegistryCommands>,
    ) -> Result<Vec<String>> {
        let registry = ".chrono-harness/config.json";
        let config_path = root.join(registry);
        if fs::symlink_metadata(root.join(".chrono-harness"))?
            .file_type()
            .is_symlink()
            || !fs::symlink_metadata(&config_path).is_ok_and(|m| m.is_file())
        {
            return fail(format!("Expected a regular host config: {registry}"));
        }
        let (selected, original) = if let Some(sites) = commands {
            let query = r#"
    if .schema == "chrono-git-configs/v1" then
        .platforms[$platform] |
        if type == "string" and length > 0 and (explode | all(. >= 32 and . != 127))
        then . else error("Missing or invalid host config for " + $platform) end
    elif (.schema | type == "string" and startswith("chrono-git-configs/")) then
        error("Unsupported host config selector: " + .schema)
    else ".chrono-harness/config.json" end"#;
            let line = if cfg!(target_os = "macos") {
                sites.selector_macos
            } else {
                sites.selector_linux
            };
            let selected = registry_output(
                root,
                &["-er", "--arg", "platform", platform, query, registry],
                line,
            )?;
            (selected, None)
        } else {
            let (selected, source) = native_registry(root, registry, platform)?;
            (selected, Some(source))
        };
        if selected
            .split('/')
            .any(|segment| !super::registry_segment(segment.as_bytes()))
        {
            return fail(format!("Invalid host config path: {selected}"));
        }
        let mut relative = Path::new(&selected);
        while !relative.as_os_str().is_empty() {
            if root
                .join(relative)
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_symlink())
            {
                return fail(format!(
                    "Symbolic link in host config path: {}",
                    relative.display()
                ));
            }
            relative = relative.parent().unwrap_or_else(|| Path::new(""));
        }
        if !root.join(&selected).is_file() {
            return fail(format!("Expected a regular host config: {selected}"));
        }
        let relative = format!("./{selected}");
        if let Some(sites) = commands {
            let output = registry_output(
                root,
                &[
                    "-er",
                    r#".tools[].program | select(startswith(".chrono-harness/bin/"))"#,
                    &relative,
                ],
                sites.programs,
            )?;
            return Ok(output
                .split('\n')
                .map(|path| {
                    path.strip_prefix(".chrono-harness/bin/")
                        .unwrap_or(path)
                        .to_owned()
                })
                .collect());
        }
        let contents = match original {
            Some(contents) if selected == registry => contents,
            _ => fs::read_to_string(root.join(&selected))?,
        };
        registered_programs(&contents, &relative)
    }

    // verus-boundary 06baa29f128f40808b9705462a2988de4b8aa60af33a731d03c6b08e39d7f822 Supply the inherited OS stdin handle to checked_input.
    fn checked(command: &mut Command, capture: bool) -> Result<Vec<u8>> {
        checked_input(command, capture, Stdio::inherit())
    }

    // verus-boundary a8f79b8be72d5e681b82fd4fe8455a59d8fc61707b101a725063efc852a0b47c Bind std::process streams, spawn the process and pass its collected output to checked_output.
    fn checked_input(command: &mut Command, capture: bool, stdin: Stdio) -> Result<Vec<u8>> {
        command.stderr(Stdio::inherit()).stdin(stdin);
        command.stdout(if capture {
            Stdio::piped()
        } else {
            Stdio::inherit()
        });
        checked_output(command.output()?)
    }

    // Signal handlers only set this flag. Diagnostics, waits and cleanup run on the main thread.
    static INTERRUPTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    // verus-boundary 8dc8e2c5771cc47b8b759b90d2381b645375387defcb965aeafebc40629bb98e Store the signal observation in the atomic flag from the OS signal handler.
    extern "C" fn interrupt_install(_: libc::c_int) {
        INTERRUPTED.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    struct InstallTraps(Vec<(libc::c_int, libc::sigaction)>);

    impl InstallTraps {
        // verus-boundary a40e4ac1f6d6d96c5cd57a03e71d5b4d89d2295c552f80965a1e0ffa1acc75b9 Install POSIX signal handlers and retain each prior disposition, preserving inherited SIG_IGN.
        fn install() -> Result<Self> {
            let mut traps = Self(Vec::new());
            for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
                // sigaction initializes previous on success. Preserve a signal ignored on entry,
                // just as a non-interactive shell does; restore each installed action on drop.
                unsafe {
                    let mut previous: libc::sigaction = std::mem::zeroed();
                    if libc::sigaction(signal, std::ptr::null(), &mut previous) != 0 {
                        return Err(io::Error::last_os_error().into());
                    }
                    if previous.sa_sigaction == libc::SIG_IGN {
                        continue;
                    }
                    let mut action: libc::sigaction = std::mem::zeroed();
                    action.sa_sigaction = interrupt_install as *const () as libc::sighandler_t;
                    action.sa_flags = libc::SA_RESTART;
                    libc::sigemptyset(&mut action.sa_mask);
                    if libc::sigaction(signal, &action, std::ptr::null_mut()) != 0 {
                        return Err(io::Error::last_os_error().into());
                    }
                    traps.0.push((signal, previous));
                }
            }
            Ok(traps)
        }
    }

    impl Drop for InstallTraps {
        // verus-boundary da80d6bd945863ad36a4b561a7eb647fc971875fddfada621c7297a114ca0426 Restore saved sigaction structures in reverse installation order on native scope exit.
        fn drop(&mut self) {
            for (signal, previous) in self.0.drain(..).rev() {
                // Each action was read from this signal before installing the temporary trap.
                unsafe {
                    libc::sigaction(signal, &previous, std::ptr::null_mut());
                }
            }
        }
    }

    // verus-boundary 9aeff10e83645843f3cbbf8818c129d324e591cdfc81f71e9698a6e047ef1b66 Read and clear the shared signal flag with one atomic swap.
    fn take_interrupt() -> bool {
        INTERRUPTED.swap(false, std::sync::atomic::Ordering::Relaxed)
    }

    // verus-boundary 6cfcb74eabda07515d89c797a3312d4039ecb79010bd73a0576c282fea290036 Read the native interrupt flag at the command boundary for result_status.
    fn command_status(status: u8) -> Result<()> {
        super::result_status(take_interrupt(), status)
    }

    // verus-boundary 7f4cd10fa61ef2cbc7c1c7de779580164accb79cfaeb9ab53295e0bc522570be Observe the Unix exit code or terminating signal and pass both to process_code.
    fn child_status(output: &std::process::Output) -> u8 {
        super::process_code(output.status.code(), output.status.signal())
    }

    // verus-boundary 8751ade7f3b1d95a9d978b995f610c46994351ce71c0757f3cff8d0b3d1d785e Expose captured stdout after result_status accepts the observed process result.
    fn checked_output(output: std::process::Output) -> Result<Vec<u8>> {
        command_status(child_status(&output))?;
        Ok(output.stdout)
    }

    fn verify(path: &Path, expected: &str) -> Result<()> {
        let canonical = path.canonicalize()?;
        let (digest, _) = crate::native::file_identity(&canonical)?;
        if digest == expected {
            Ok(())
        } else {
            fail(format!("SHA-256 mismatch for {}", path.display()))
        }
    }

    // verus-boundary a80907a3b41f21fe776103a63ebaec3af3bfc023c7185e5877b31aa63aaa8573 Supply inherited stdin for execution at a registered shell source location.
    fn shell_output(
        root: &Path,
        command: &mut Command,
        source_line: Option<u64>,
        capture: bool,
    ) -> Result<std::process::Output> {
        shell_input(root, command, source_line, None, capture, Stdio::inherit())
    }

    // verus-boundary cccc074c9e89f07c301ecc32841aeaaad655158ec86baa20b9c0c45ab4bcd4f0 Read the current native environment and stream handles for shell_io.
    fn shell_input(
        root: &Path,
        command: &mut Command,
        source_line: Option<u64>,
        definition: Option<&Path>,
        capture: bool,
        stdin: Stdio,
    ) -> Result<std::process::Output> {
        let stdout = if capture {
            Stdio::piped()
        } else {
            Stdio::inherit()
        };
        shell_io(root, command, source_line, definition, stdin, stdout)
    }

    fn shell_io(
        root: &Path,
        command: &mut Command,
        source_line: Option<u64>,
        definition: Option<&Path>,
        stdin: Stdio,
        stdout: Stdio,
    ) -> Result<std::process::Output> {
        let name = command.get_program().to_owned();
        command_status(0)?;
        let output = command
            .current_dir(root)
            .stdin(stdin)
            .stderr(Stdio::inherit())
            .stdout(stdout)
            .output();
        match output {
            Ok(output) => Ok(output),
            Err(error) => {
                let missing = error.kind() == io::ErrorKind::NotFound;
                let denied = error.kind() == io::ErrorKind::PermissionDenied;
                if !missing && !denied {
                    return Err(error.into());
                }
                let macos = cfg!(target_os = "macos");
                let mut program = PathBuf::from(&name);
                if macos && denied {
                    if let Some(path) = env::var_os("PATH").and_then(|path| {
                        env::split_paths(&path)
                            .map(|dir| dir.join(&name))
                            .find(|candidate| root.join(candidate).exists())
                    }) {
                        program = path;
                    }
                }
                let reason = match (missing, macos) {
                    (true, true) => "command not found",
                    (true, false) => "not found",
                    (false, _) => "Permission denied",
                };
                let mut message = format!("{}: {reason}", program.display());
                if let (Some(entry), Some(line)) =
                    (env::var_os("CHRONO_PUBLIC_SH_ENTRY"), source_line)
                {
                    let entry = if macos {
                        definition.unwrap_or_else(|| Path::new(&entry))
                    } else {
                        Path::new(&entry)
                    }
                    .display();
                    message = if macos {
                        format!("{entry}: line {line}: {message}")
                    } else {
                        format!("{entry}: {line}: {message}")
                    };
                }
                Err(Failure {
                    status: super::shell_lookup_status(missing, denied, macos),
                    message: Some(message),
                })
            }
        }
    }

    enum ScratchDirectory {
        Native(TempDir),
        Host(PathBuf),
    }
    impl ScratchDirectory {
        // verus-boundary 2d1f43a876964f64c00d8687a211ab7a44da5f1331c2df4f292ef7708b036c75 Borrow the filesystem path from either a TempDir handle or a host-created path.
        fn path(&self) -> &Path {
            match self {
                Self::Native(temp) => temp.path(),
                Self::Host(path) => path,
            }
        }
        fn create(
            root: &Path,
            plan: &Plan,
            parent: &Path,
            prefix: &str,
            step: &str,
        ) -> Result<Self> {
            if !plan.observes_command("work") {
                return Ok(Self::Native(
                    tempfile::Builder::new().prefix(prefix).tempdir_in(parent)?,
                ));
            }
            let template = parent.join(format!("{prefix}XXXXXXXX"));
            let output = shell_output(
                root,
                Command::new("mktemp").arg("-d").arg(template),
                plan.command_lines.get(step).copied(),
                true,
            )?;
            if !output.status.success() {
                command_status(child_status(&output))?;
            }
            let bytes = output.stdout;
            use std::os::unix::ffi::OsStringExt;
            let mut value = bytes;
            while value.last() == Some(&b'\n') {
                value.pop();
            }
            let path = PathBuf::from(OsString::from_vec(value));
            // Only the directory created inside the requested parent may enter recursive cleanup.
            if path.parent() != Some(parent)
                || !path
                    .file_name()
                    .is_some_and(|name| name.as_encoded_bytes().starts_with(prefix.as_bytes()))
                || !path.symlink_metadata().is_ok_and(|m| m.is_dir())
            {
                return fail("mktemp did not return the requested directory");
            }
            Ok(Self::Host(path))
        }
    }

    // verus-boundary c07c1ef84c1754012fa0dddec6493ab61cd380b8efac3c1477126f39dcfeb7d2 Emit the optional diagnostic once to stderr and return the error without that message.
    fn report_error<T>(result: Result<T>) -> Result<T> {
        result.map_err(|mut failure| {
            if let Some(message) = failure.message.take() {
                eprintln!("{message}");
            }
            failure
        })
    }
    struct Selected {
        name: String,
        version: String,
        expected: String,
    }
    fn github_token() -> Result<Option<OsString>> {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let token = match ["GITHUB_TOKEN", "GH_TOKEN"]
            .into_iter()
            .filter_map(env::var_os)
            .find(|s| !s.is_empty())
        {
            Some(token) => token,
            None => {
                let result = Command::new("gh")
                    .args(["auth", "token", "--hostname", "github.com"])
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .output();
                let output = match result {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
                    Err(e) => return Err(e.into()),
                    Ok(out) if out.status.code() == Some(1) => return Ok(None),
                    Ok(out) if out.status.success() => out.stdout,
                    Ok(_) => return fail("Unable to query gh login for github.com"),
                };
                let bytes = output
                    .strip_suffix(b"\r\n")
                    .or_else(|| output.strip_suffix(b"\n"))
                    .unwrap_or(&output);
                OsString::from_vec(bytes.to_vec())
            }
        };
        if token.is_empty() || !token.as_bytes().iter().all(u8::is_ascii_graphic) {
            return fail("Invalid GitHub credential");
        }
        Ok(Some(token))
    }

    struct ReceiptInputs {
        request_path: PathBuf,
        request_sha256: String,
        pins: Vec<u8>,
    }

    struct Installer<'a> {
        root: PathBuf,
        plan: &'a Plan,
        work: ScratchDirectory,
        downloads: Option<ScratchDirectory>,
        token: Option<OsString>,
        machine: &'static str,
        platform: &'static str,
        other: &'static str,
        channel: Option<String>,
        config_dir: PathBuf,
        ignored: OsString,
        trusted: OsString,
        environment_exported: bool,
        manifest: PathBuf,
        receipt: String,
        receipt_inputs: Option<ReceiptInputs>,
        programs: Vec<String>,
        selected: Vec<Selected>,
        verified: BTreeMap<String, PathBuf>,
    }

    impl Installer<'_> {
        // verus-boundary 44d9e356f794f6027667300bbfda61c317e723e4ae42032487761fd57e7fea39 Construct the mise process with the host root, ignored and trusted configuration paths.
        fn mise(&self) -> Command {
            let mut command = Command::new("mise");
            command
                .current_dir(&self.root)
                .env("MISE_IGNORED_CONFIG_PATHS", &self.ignored)
                .env("MISE_TRUSTED_CONFIG_PATHS", &self.trusted);
            command
        }
        fn disabled_tools(&self) -> Result<Vec<u8>> {
            let args = ["settings", "get", "disable_tools"];
            if !super::observe_initial_command(
                self.plan.selection == Selection::HostReceipt,
                self.plan.mise_settings_line.is_some(),
            ) {
                return checked(self.mise().args(args), true);
            }
            self.host_command("mise", &args, self.plan.mise_settings_line)
        }
        // verus-boundary ee59cf5c8ba9094d30bdd80a93bb6f58b1a270a849e2e4b58351fe993ffa37cd Bind host argv and source location to captured shell_output and decode its status.
        fn host_command(&self, name: &str, args: &[&str], line: Option<u64>) -> Result<Vec<u8>> {
            checked_output(shell_output(
                &self.root,
                Command::new(name).args(args),
                line,
                true,
            )?)
        }
        // verus-boundary 8f07cc176ca8c74f47cfd1f7e732097eebc9a6b18f21609e6f28100353f963dc Run the file command with inherited streams and propagate checked_output errors.
        fn file_command(&self, step: &str, command: &mut Command) -> Result<()> {
            checked_output(self.shell_step(step, command, false)?)?;
            Ok(())
        }

        fn shell_step(
            &self,
            step: &str,
            command: &mut Command,
            capture: bool,
        ) -> Result<std::process::Output> {
            let definition = match step {
                "verified_path" | "binding_which" | "publish" | "remove_empty" | "fixed_table" => {
                    self.plan.channel_definition.as_deref()
                }
                _ => None,
            };
            self.export_to(command);
            shell_input(
                &self.root,
                command,
                self.plan.command_lines.get(step).copied(),
                definition,
                capture,
                Stdio::inherit(),
            )
        }

        // verus-boundary e1985c170d8ff7bedeb15a43997ef232bd082ce779fb0c4980dc3c64abbd11ad Populate the child process environment with the host's exported mise paths.
        fn export_to(&self, command: &mut Command) {
            if self.environment_exported {
                command
                    .env("MISE_IGNORED_CONFIG_PATHS", &self.ignored)
                    .env("MISE_TRUSTED_CONFIG_PATHS", &self.trusted);
            }
        }

        fn external(&self, step: &str, command: &mut Command, capture: bool) -> Result<Vec<u8>> {
            if self.plan.observes_command(step) {
                checked_output(self.shell_step(step, command, capture)?)
            } else {
                checked(command, capture)
            }
        }
        fn verify_file(&self, path: &Path, expected: &str) -> Result<()> {
            if !self.plan.observes_command("digest_shasum") {
                return verify(path, expected);
            }
            use std::os::unix::fs::PermissionsExt;
            let search = env::var_os("PATH").unwrap_or_default();
            let sha256sum = env::split_paths(&search).any(|dir| {
                self.root
                    .join(dir)
                    .join("sha256sum")
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            });
            let (mut command, step) = if sha256sum {
                (Command::new("sha256sum"), "digest_sha256sum")
            } else {
                let mut cmd = Command::new("shasum");
                cmd.args(["-a", "256"]);
                (cmd, "digest_shasum")
            };
            self.export_to(&mut command);
            let bytes = checked_output(shell_input(
                &self.root,
                &mut command,
                self.plan.command_lines.get(step).copied(),
                None,
                true,
                fs::File::open(path)?.into(),
            )?)?;
            let output = String::from_utf8_lossy(&bytes);
            let digest = output
                .trim_end_matches('\n')
                .split(' ')
                .next()
                .unwrap_or_default();
            if digest != expected {
                return fail(format!("SHA-256 mismatch for {}", path.display()));
            }
            Ok(())
        }
        fn which(&self, name: &str, staged: bool) -> Result<PathBuf> {
            let mut command = self.mise();
            if staged {
                command.arg("-C").arg(self.work.path());
            }
            let bytes = self.external(
                if staged {
                    "installed_which"
                } else {
                    "binding_which"
                },
                command.arg("which").arg(name),
                true,
            )?;
            use std::os::unix::ffi::OsStringExt;
            let mut path = bytes;
            while path.last() == Some(&b'\n') {
                path.pop();
            }
            Ok(PathBuf::from(OsString::from_vec(path)))
        }
        fn host_pages(&self, seed: &Path, repository: &str, pages: &Path) -> Result<()> {
            use std::io::Seek;
            self.file_command("pages", Command::new("mkdir").arg(pages))?;
            for page in 1u64.. {
                let headers = pages.join(format!("{page:020}.headers"));
                let body = pages.join(format!("{page:020}.json"));
                let mut curl = Command::new("curl");
                curl.env_remove("GITHUB_TOKEN").env_remove("GH_TOKEN");
                curl.current_dir(&self.root).args([
                    "--disable",
                    "--proto",
                    "=https",
                    "--fail",
                    "--silent",
                    "--show-error",
                ]);
                // The credential is delivered on stdin just as in the original curl invocation.
                let mut input = tempfile::tempfile()?;
                if let Some(token) = &self.token {
                    use std::os::unix::ffi::OsStrExt;
                    curl.args(["-H", "@-"]);
                    input.write_all(b"Authorization: Bearer ")?;
                    input.write_all(token.as_bytes())?;
                }
                input.write_all(b"\n")?;
                input.rewind()?;
                curl.arg("-D").arg(&headers).arg("-o").arg(body)
                    .arg(format!("https://api.github.com/repos/{repository}/releases?per_page=100&page={page}"));
                self.export_to(&mut curl);
                if let Err(error) = report_error(
                    shell_input(
                        &self.root,
                        &mut curl,
                        self.plan.command_lines.get("fetch_page").copied(),
                        None,
                        false,
                        input.into(),
                    )
                    .and_then(checked_output),
                ) {
                    if let Ok(response) = fs::read_to_string(&headers) {
                        let limited = response.lines().any(|line| {
                            line.split_once(':').is_some_and(|(name, value)| {
                                name.eq_ignore_ascii_case("x-ratelimit-remaining")
                                    && value.trim() == "0"
                            })
                        });
                        match response
                            .lines()
                            .filter(|l| l.starts_with("HTTP/"))
                            .next_back()
                            .and_then(|l| l.split_ascii_whitespace().nth(1))
                        {
                            Some("429") => eprintln!("GitHub API rate limit reached."),
                            Some("403") if limited => eprintln!("GitHub API rate limit reached."),
                            Some("401" | "403") => eprintln!("GitHub API access denied."),
                            _ => {}
                        }
                    }
                    eprintln!("Failed to read releases for {repository} (page {page}).");
                    return Err(error);
                }
                let bytes = self.external(
                    "page_state",
                    Command::new(seed)
                        .current_dir(&self.root)
                        .args(["resolve-install-v1", "--page-state"])
                        .arg(headers),
                    true,
                )?;
                let text = String::from_utf8_lossy(&bytes);
                let state = text.trim_end_matches('\n');
                match super::page_state(state) {
                    super::PageState::Next => continue,
                    super::PageState::Done => return Ok(()),
                    super::PageState::Invalid => {
                        return fail(format!("Unexpected release page state: {state}"));
                    }
                }
            }
            fail("Release page count overflow")
        }
        fn dynamic(&mut self, tool: &Tool, selector: &str) -> Result<()> {
            if self.downloads.is_none() {
                let supplied = env::temp_dir().canonicalize()?;
                let parent = if supplied.starts_with(&self.root) {
                    Path::new("/tmp")
                } else {
                    &supplied
                };
                self.downloads = Some(ScratchDirectory::create(
                    &self.root,
                    self.plan,
                    parent,
                    "chrono-install.",
                    "downloads",
                )?);
                let downloads = self.downloads.as_ref().unwrap();
                let executable = downloads.path().join("chrono-host-release");
                let resolver = &self.plan.resolver;
                let directory = downloads.path().file_name().unwrap().to_string_lossy();
                let url = format!(
                    "https://github.com/chrono-harness/chrono-harness-host-release/releases/download/v{}/chrono-host-release-{}?request={directory}",
                    resolver.version, self.machine
                );
                self.external(
                    "download_seed",
                    Command::new("curl")
                        .current_dir(&self.root)
                        .args([
                            "--disable",
                            "--proto",
                            "=https",
                            "--proto-redir",
                            "=https",
                            "--fail",
                            "--silent",
                            "--show-error",
                            "--location",
                        ])
                        .arg(url)
                        .arg("-o")
                        .arg(&executable),
                    false,
                )?;
                let digest = if self.platform == "linux-x64" {
                    &resolver.linux_sha256
                } else {
                    &resolver.macos_sha256
                };
                self.verify_file(&executable, digest)?;
                // Resolve once after verifying the selector, only for dynamic installs.
                self.token = github_token()?;
                use std::os::unix::fs::PermissionsExt;
                if self.plan.observes_command("executable") {
                    self.file_command(
                        "executable",
                        Command::new("chmod").arg("700").arg(&executable),
                    )?;
                } else {
                    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
                }
            }
            let downloads = self.downloads.as_ref().unwrap().path();
            let seed = downloads.join("chrono-host-release");
            let (_, repo) = tool
                .repository
                .split_once('/')
                .ok_or_else(|| Failure::from("Invalid release repository".to_owned()))?;
            if !asset_identity::valid_name(repo.as_bytes()) {
                return fail("Invalid release repository");
            }
            let pages = downloads.join(repo);
            if !pages.is_dir() && self.plan.observes_command("pages") {
                self.host_pages(&seed, &tool.repository, &pages)?;
            } else if !pages.is_dir() {
                let mut request = Command::new(&seed);
                request
                    .current_dir(&self.root)
                    .args(["resolve-install-v1", "--download-pages", &tool.repository])
                    .arg(&pages);
                if let Some(token) = &self.token {
                    request.env("GITHUB_TOKEN", token);
                }
                checked(&mut request, false)?;
            }
            let mut inputs = fs::read_dir(&pages)?
                .map(|entry| entry.map(|e| e.path()))
                .collect::<io::Result<Vec<_>>>()?;
            inputs.retain(|p| p.extension().is_some_and(|x| x == "json"));
            inputs.sort();
            let refresh = self.plan.resolver.output == RecipeOutput::MiseToolWithSed;
            let mut command = Command::new(seed);
            command
                .args([
                    "resolve-install-v1",
                    super::resolver_flag(refresh),
                    &tool.command,
                    &tool.repository,
                    selector,
                ])
                .arg(format!("{}-linux-x86_64", tool.command))
                .arg(format!("{}-macos-aarch64", tool.command))
                .args(inputs);
            if refresh {
                // Both shell redirections take effect before their command is launched.
                // Keep its partial output visible until the installer's existing trap cleans up.
                let intermediate = self.work.path().join("release.toml");
                let plain = fs::File::create(&intermediate)?;
                self.export_to(&mut command);
                checked_output(shell_io(
                    &self.root,
                    &mut command,
                    self.plan.command_lines.get("resolve").copied(),
                    None,
                    Stdio::inherit(),
                    plain.into(),
                )?)?;
                let manifest = fs::OpenOptions::new().append(true).open(&self.manifest)?;
                let directory = downloads.file_name().unwrap().to_string_lossy();
                let expression = format!(r#"s|", checksum = |?request={directory}", checksum = |"#);
                let mut sed = Command::new("sed");
                sed.arg(expression).arg(&intermediate);
                self.export_to(&mut sed);
                checked_output(shell_io(
                    &self.root,
                    &mut sed,
                    self.plan.command_lines.get("refresh_recipe").copied(),
                    None,
                    Stdio::inherit(),
                    manifest.into(),
                )?)?;
            } else {
                let bytes = self.external("resolve", &mut command, true)?;
                fs::OpenOptions::new()
                    .append(true)
                    .open(&self.manifest)?
                    .write_all(&bytes)?;
            }
            Ok(())
        }
        fn resolve(&mut self) -> Result<()> {
            let fixed = if super::accepts_ci_pins(
                self.plan.selection == Selection::Receipt,
                self.channel.is_some(),
                self.plan.ignore_ci_fixed_pins,
            ) {
                env::var_os("CHRONO_CI_FIXED_PINS").filter(|p| !p.is_empty())
            } else {
                None
            };
            let fixed_text = match (fixed, self.plan.command_lines.get("fixed_pins")) {
                (Some(path), Some(line)) => {
                    let output = fs::File::create(&self.manifest)?;
                    checked_output(shell_io(
                        &self.root,
                        Command::new("cat").arg(path),
                        Some(*line),
                        None,
                        Stdio::inherit(),
                        output.into(),
                    )?)?;
                    fs::read_to_string(&self.manifest)?
                }
                (path, _) => {
                    let text = match path {
                        Some(path) => fs::read_to_string(path)?,
                        None => String::new(),
                    };
                    fs::write(&self.manifest, &text)?;
                    text
                }
            };
            let disabled = self.disabled_tools()?;
            let disabled = String::from_utf8(disabled).map_err(|e| e.to_string())?;
            if self.plan.selection == Selection::Receipt
                && self.plan.command_lines.contains_key("work")
            {
                fs::File::create(self.work.path().join("versions.toml"))?;
            }
            validate_target(&self.root, self.plan.selection)?;
            self.environment_exported = self.plan.command_lines.contains_key("version");
            let pins = if let Some(inputs) = &self.receipt_inputs {
                // All per-tool mise reads must use the same bytes as the recorded digest.
                let snapshot = self.work.path().join("chrono-harness.toml");
                fs::write(&snapshot, &inputs.pins)?;
                snapshot
            } else {
                self.config_dir.join("chrono-harness.toml")
            };
            let local = std::cell::OnceCell::new();
            let shell_files = self.plan.command_lines.contains_key("version");
            let mut checksums = if shell_files {
                Some(fs::File::create(self.work.path().join("checksums"))?)
            } else {
                None
            };
            for tool in &self.plan.tools {
                if !asset_identity::valid_name(tool.command.as_bytes()) {
                    return fail("Invalid tool name");
                }
                let selector = self
                    .channel
                    .clone()
                    .unwrap_or_else(|| tool.selector.clone());
                let key = format!("http:{}", tool.command);
                let disabled = disabled.contains(&format!("\"{key}\""));
                let table = format!("[tools.\"{key}\"]");
                let has_fixed = if !disabled
                    && self.channel.is_none()
                    && self.plan.command_lines.contains_key("fixed_table")
                {
                    match env::var_os("CHRONO_CI_FIXED_PINS").filter(|p| !p.is_empty()) {
                        Some(path) => report_error(self.shell_step(
                            "fixed_table",
                            Command::new("grep").arg("-Fqx").arg(&table).arg(path),
                            false,
                        ))
                        .is_ok_and(|o| o.status.success()),
                        None => false,
                    }
                } else {
                    fixed_text.lines().any(|line| line == table)
                };
                let source = match recipe(
                    disabled,
                    selector == "pinned",
                    has_fixed,
                    self.channel.is_some(),
                ) {
                    Recipe::Disabled => continue,
                    Recipe::Pinned => &pins,
                    Recipe::FixedCi => &self.manifest,
                    Recipe::Resolve => {
                        if super::may_reuse_exact(
                            self.channel.is_some(),
                            self.plan.selection == Selection::MiseOverlay,
                            super::exact_tag(selector.as_bytes()),
                        ) && local
                            .get_or_init(|| {
                                fs::read_to_string(&pins)
                                    .ok()
                                    .and_then(|text| toml::from_str::<toml::Value>(&text).ok())
                            })
                            .as_ref()
                            .is_some_and(|settings| local_recipe(settings, &key, tool))
                        {
                            &pins
                        } else {
                            self.dynamic(tool, &selector)?;
                            &self.manifest
                        }
                    }
                };
                let receipt = self.plan.selection != Selection::MiseOverlay && selector != "pinned";
                let settings = if self.plan.observes_command("version") {
                    None
                } else {
                    Some(
                        toml::from_str::<toml::Value>(&fs::read_to_string(source)?)
                            .map_err(|e| e.to_string())?,
                    )
                };
                let value = |platform: Option<&str>| -> Result<String> {
                    if let Some(data) = &settings {
                        let entry = data
                            .get("tools")
                            .and_then(|tools| tools.get(&key))
                            .ok_or_else(|| format!("missing mise recipe: {key}"))?;
                        return match platform {
                            Some(p) => entry
                                .get("platforms")
                                .and_then(|all| all.get(p))
                                .and_then(|row| row.get("checksum"))
                                .and_then(|v| v.as_str())
                                .map(str::to_owned)
                                .ok_or_else(|| format!("missing checksum for {key} on {p}").into()),
                            None => entry
                                .get("version")
                                .and_then(|v| v.as_str())
                                .map(str::to_owned)
                                .ok_or_else(|| format!("missing version for {key}").into()),
                        };
                    }
                    let field = platform.map_or_else(
                        || "version".to_owned(),
                        |p| format!("platforms.{p}.checksum"),
                    );
                    let bytes = self.external(
                        match platform {
                            None => "version",
                            Some(p) if p == self.platform => "checksum",
                            Some(_) => "other_checksum",
                        },
                        self.mise()
                            .args(["config", "get", "--file"])
                            .arg(source)
                            .arg(format!("tools.\"{key}\".{field}")),
                        true,
                    )?;
                    Ok(String::from_utf8(bytes)
                        .map_err(|e| e.to_string())?
                        .trim_end_matches('\n')
                        .to_owned())
                };
                let version = value(None)?;
                let expected = value(Some(self.platform))?;
                if receipt {
                    let other = value(Some(self.other))?;
                    let (linux, mac) = if self.platform == "linux-x64" {
                        (&expected, &other)
                    } else {
                        (&other, &expected)
                    };
                    let line = format!(
                        "{} = [\"{version}\", \"{linux}\", \"{mac}\"]\n",
                        tool.command
                    );
                    if shell_files {
                        fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(self.work.path().join("versions.toml"))?
                            .write_all(line.as_bytes())?;
                    }
                    self.receipt.push_str(&line);
                }
                if let Some(checksums) = &mut checksums {
                    writeln!(checksums, "{} {expected}", tool.command)?;
                }
                self.selected.push(Selected {
                    name: tool.command.clone(),
                    version,
                    expected,
                });
            }
            Ok(())
        }
        fn install(&self) -> Result<()> {
            if !self.selected.is_empty() {
                let mut command = self.mise();
                command.arg("-C").arg(self.work.path()).arg("install");
                for tool in &self.selected {
                    command.arg(format!("http:{}@{}", tool.name, tool.version));
                }
                self.external("install_selected", &mut command, false)?;
            }
            self.external(
                "install_remaining",
                self.mise().arg("-C").arg(self.work.path()).arg("install"),
                false,
            )?;
            Ok(())
        }
        fn verify(&mut self) -> Result<()> {
            for tool in &self.selected {
                let path = self.which(&tool.name, true)?;
                self.verify_file(
                    &path,
                    tool.expected
                        .strip_prefix("sha256:")
                        .unwrap_or(&tool.expected),
                )?;
                if super::record_selected_path(
                    self.plan.selection == Selection::HostReceipt,
                    self.plan.bind_registered,
                    self.plan.command_lines.contains_key("verified_path"),
                ) {
                    fs::write(
                        self.work.path().join(format!("{}.path", tool.name)),
                        path.as_os_str().as_encoded_bytes(),
                    )?;
                }
                self.verified.insert(tool.name.clone(), path);
            }
            Ok(())
        }
        fn publish(&mut self) -> Result<()> {
            if let Some(inputs) = &self.receipt_inputs {
                let pins = self.config_dir.join("chrono-harness.toml");
                let pins_sha256 = hex::encode(Sha256::digest(&inputs.pins));
                if !super::receipt_inputs_match(
                    &pins_sha256,
                    &inputs.request_sha256,
                    &crate::native::file_identity(&pins)?.0,
                    &crate::native::file_identity(&inputs.request_path)?.0,
                ) {
                    return fail("Installation inputs changed before publication.");
                }
                if !self.receipt.is_empty() {
                    self.receipt.push_str(&format!(
                        "_chrono_pins_sha256 = \"{}\"\n_chrono_request_sha256 = \"{}\"\n",
                        pins_sha256, inputs.request_sha256
                    ));
                }
            }
            fn remove(path: &Path) -> Result<()> {
                match fs::remove_file(path) {
                    Ok(()) => Ok(()),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                    Err(e) => Err(e.into()),
                }
            }
            validate_target(&self.root, self.plan.selection)?;
            let legacy = self.config_dir.join("zz-chrono-harness-resolved.toml");
            if self.plan.selection == Selection::MiseOverlay {
                if self.manifest.metadata()?.len() == 0 {
                    return if self.plan.observes_command("remove_empty") {
                        self.file_command("remove_empty", Command::new("rm").arg("-f").arg(&legacy))
                    } else {
                        remove(&legacy)
                    };
                }
                if self.plan.observes_command("publish") {
                    return self.file_command(
                        "publish",
                        Command::new("mv").arg("-f").arg(&self.manifest).arg(legacy),
                    );
                }
                fs::rename(&self.manifest, legacy)?;
                return Ok(());
            }
            let directory = self.root.join(".chrono-harness/state/tool-selection");
            let receipt = directory.join("versions.toml");
            if self.receipt.is_empty() {
                if self.plan.observes_command("remove_empty") {
                    self.file_command("remove_empty", Command::new("rm").arg("-f").arg(&receipt))?;
                } else {
                    remove(&receipt)?;
                }
            } else {
                if self.plan.observes_command("selection") {
                    self.file_command(
                        "selection",
                        Command::new("mkdir").arg("-p").arg(&directory),
                    )?;
                } else {
                    fs::create_dir_all(&directory)?;
                }
                validate_target(&self.root, self.plan.selection)?;
                let staged = self.work.path().join("versions.toml");
                fs::write(&staged, &self.receipt)?;
                if self.plan.observes_command("publish") {
                    self.file_command(
                        "publish",
                        Command::new("mv")
                            .arg("-f")
                            .arg(staged)
                            .arg(directory.join("")),
                    )?;
                } else {
                    fs::rename(staged, receipt)?;
                }
            }
            if self.plan.observes_command("remove_legacy") {
                self.file_command("remove_legacy", Command::new("rm").arg("-f").arg(legacy))
            } else {
                remove(&legacy)
            }
        }
        fn bind(&self) -> Result<()> {
            if !self.plan.bind_registered {
                return Ok(());
            }
            let bin = self.root.join(".chrono-harness/bin");
            if fs::symlink_metadata(&bin).is_ok_and(|m| m.file_type().is_symlink()) {
                return fail(
                    "Cannot bind installed tools through symbolic link .chrono-harness/bin",
                );
            }
            if self.plan.observes_command("bin") {
                self.file_command(
                    "bin",
                    Command::new("mkdir").args(["-p", ".chrono-harness/bin"]),
                )?;
            } else {
                fs::create_dir_all(&bin)?;
            }
            if self.plan.command_lines.contains_key("record_mise") {
                use std::os::unix::fs::PermissionsExt;
                let path = env::var_os("PATH").unwrap_or_default();
                let found = env::split_paths(&path)
                    .map(|dir| dir.join("mise"))
                    .find(|p| {
                        self.root
                            .join(p)
                            .metadata()
                            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                    })
                    .unwrap_or_default();
                // The substitution is an argument to the shell's record function. Its stdout
                // is recorded even when realpath exits unsuccessfully.
                let mut bytes = report_error(self.shell_step(
                    "record_mise",
                    Command::new("realpath").arg(found),
                    true,
                ))
                .map(|output| output.stdout)
                .unwrap_or_default();
                while bytes.last() == Some(&b'\n') {
                    bytes.pop();
                }
                fs::write(self.work.path().join("mise.path"), bytes)?;
            }
            let host_programs;
            let programs = if super::read_registry(
                self.plan.bind_registered,
                self.plan.selection == Selection::HostReceipt,
                true,
            ) {
                let name = ".chrono-harness/config.json";
                // jq supplies the platform's JSON decoding, input line numbers and file diagnostics.
                // Rust selects the registered commands before the first binding is created.
                let raw = self.host_command(
                    "jq",
                    &["-c", "input_line_number, .tools", name],
                    self.plan.registry_line,
                )?;
                let raw = std::str::from_utf8(&raw).map_err(|e| e.to_string())?;
                let mut lines = raw.lines();
                let mut names = Vec::new();
                while let Some(number) = lines.next() {
                    let line = number.parse::<usize>().map_err(|e| e.to_string())?;
                    let tools = lines
                        .next()
                        .ok_or_else(|| "missing jq tool data".to_owned())?;
                    let tools = serde_json::from_str(tools).map_err(|e| e.to_string())?;
                    names.extend(registered_tools(tools, name, line)?);
                }
                host_programs = require_registered(names)?;
                &host_programs
            } else {
                &self.programs
            };
            for name in programs {
                if name.is_empty() || matches!(name.as_str(), "." | "..") || name.contains('/') {
                    return fail(format!(
                        "Invalid registered executable: .chrono-harness/bin/{name}"
                    ));
                }
                let destination = bin.join(name);
                if fs::symlink_metadata(&destination).is_ok_and(|m| !m.file_type().is_symlink()) {
                    return fail(format!(
                        "Cannot bind the installed tool over .chrono-harness/bin/{name}"
                    ));
                }
                let recorded = self.work.path().join(format!("{name}.path"));
                let path = if self.plan.observes_command("verified_path") && recorded.is_file() {
                    use std::os::unix::ffi::OsStringExt;
                    let mut bytes =
                        self.external("verified_path", Command::new("cat").arg(recorded), true)?;
                    while bytes.last() == Some(&b'\n') {
                        bytes.pop();
                    }
                    PathBuf::from(OsString::from_vec(bytes))
                } else if name == "mise"
                    && self.plan.selection == Selection::MiseOverlay
                    && !self.plan.command_lines.contains_key("record_mise")
                {
                    let search = env::var_os("PATH").unwrap_or_default();
                    let located = env::split_paths(&search)
                        .map(|dir| dir.join(name))
                        .find(|p| p.is_file())
                        .ok_or_else(|| "missing mise executable".to_owned())?;
                    located.canonicalize()?
                } else if let Some(verified) = self.verified.get(name) {
                    verified.clone()
                } else {
                    self.which(name, false)?
                };
                if self.plan.observes_command("link") {
                    self.file_command(
                        "link",
                        Command::new("ln")
                            .arg("-sfn")
                            .arg(path)
                            .arg(Path::new(".chrono-harness/bin").join(name)),
                    )?;
                    continue;
                }
                let link = self.work.path().join("binding");
                symlink(path, &link)?;
                fs::rename(&link, destination)?;
            }
            Ok(())
        }
    }
    impl Transaction<Step, Failure> for Installer<'_> {
        fn apply(&mut self, step: Step) -> Result<bool> {
            command_status(0)?;
            match step {
                Step::Resolve => self.resolve(),
                Step::Install => self.install(),
                Step::Verify => self.verify(),
                Step::PublishSelection => self.publish(),
                Step::BindPrograms => self.bind(),
            }?;
            Ok(true)
        }
    }

    #[derive(Deserialize)]
    struct ActionTool {
        bin: String,
        platforms: BTreeMap<String, ActionAsset>,
    }
    #[derive(Deserialize)]
    struct ActionAsset {
        url: String,
        checksum: String,
    }

    /// Keep the declared installation order, including a primary tool followed by its companion.
    #[derive(Deserialize)]
    struct ActionPin {
        #[serde(deserialize_with = "ordered_action_tools")]
        tools: Vec<ActionTool>,
    }
    // verus-boundary 601cc8b04b3d42cdd7433c2a91b13ae6c51b7df495511bc2350018d28a2918b2 Supply serde's ordered map visitor when decoding action tool declarations.
    fn ordered_action_tools<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Vec<ActionTool>, D::Error> {
        struct Tools;
        impl<'de> serde::de::Visitor<'de> for Tools {
            type Value = Vec<ActionTool>;
            // verus-boundary ee415cacf39c9e4b55a29e881d270de0696cc610b21768095a662e524f2752ea Write the expected TOML map type into serde's diagnostic formatter.
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an ordered table of component tools")
            }
            // verus-boundary 6d2ed6231343d98b5982684375286705f83bc6e2ea45a109d114d41913439194 Obtain map entries through serde MapAccess in their wire order and propagate decode failures.
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut tools = Vec::new();
                while let Some((_, row)) = map.next_entry::<String, ActionTool>()? {
                    tools.push(row);
                }
                Ok(tools)
            }
        }
        deserializer.deserialize_map(Tools)
    }

    // verus-boundary d5f74fda9347626c66dd65e62deecc9bc71e254b4793a8119247de95d79fc7df Read the named environment variable and report missing or non-Unicode input.
    fn action_env(key: &str) -> Result<String> {
        env::var(key).map_err(|_| Failure::from(format!("missing {key}")))
    }

    fn action_platform_key() -> Result<&'static str> {
        let os = action_env("RUNNER_OS")?;
        let arch = action_env("RUNNER_ARCH")?;
        use super::ActionPlatform;
        let platform = match super::action_platform(&os, &arch) {
            ActionPlatform::LinuxX64 => "linux-x64",
            ActionPlatform::LinuxArm64 => "linux-arm64",
            ActionPlatform::MacArm64 => "macos-arm64",
            ActionPlatform::Unsupported => {
                return Err(Failure {
                    status: 2,
                    message: Some(format!("Unsupported platform {os}/{arch}")),
                });
            }
        };
        Ok(platform)
    }

    fn install_action_program(
        program: &str,
        contents: &str,
        platform: &str,
        repository: Option<&str>,
    ) -> Result<(PathBuf, bool)> {
        use std::os::unix::fs::PermissionsExt;
        let recipe: ActionPin = toml::from_str(contents).map_err(|e| e.to_string())?;
        let mut binaries = BTreeSet::new();
        let mut selected = Vec::new();
        for row in recipe.tools {
            if !asset_identity::valid_name(row.bin.as_bytes()) {
                return fail(format!("invalid release name: {:?}", row.bin));
            }
            let asset = row
                .platforms
                .into_iter()
                .find(|(name, _)| name == platform)
                .map(|(_, value)| value)
                .ok_or_else(|| format!("{} has no fixed release asset for {platform}", row.bin))?;
            if let Some(repository) = repository {
                let release = format!("https://github.com/{repository}/releases/download/");
                let suffix = asset
                    .url
                    .strip_prefix(&release)
                    .ok_or("asset outside its registered release repository".to_owned())?;
                if !suffix.split_once('/').is_some_and(|(tag, file)| {
                    [tag, file]
                        .iter()
                        .all(|value| asset_identity::valid_name(value.as_bytes()))
                }) || !asset
                    .checksum
                    .strip_prefix("sha256:")
                    .is_some_and(|hash| asset_identity::valid_hex(hash.as_bytes(), 64))
                    || !binaries.insert(row.bin.clone())
                {
                    return fail("invalid or duplicate registered component asset");
                }
            }
            selected.push((row.bin, asset));
        }
        // The job consumes installed executables after this process exits. Failures after
        // directory creation leave the same partial files available to runner diagnostics.
        let directory = tempfile::Builder::new()
            .prefix("chrono-component.")
            .rand_bytes(8)
            .tempdir_in(action_env("RUNNER_TEMP")?)?
            .keep();
        let nonce = directory
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| "invalid installation directory".to_owned())?;
        for (name, asset) in selected {
            let executable = directory.join(name);
            checked(
                Command::new("curl")
                    .args([
                        "--disable",
                        "--fail",
                        "--silent",
                        "--show-error",
                        "--location",
                        "--header",
                        "Cache-Control: no-cache",
                    ])
                    .arg(format!("{}?request={nonce}", asset.url))
                    .arg("--output")
                    .arg(&executable),
                false,
            )?;
            let (actual, _) = crate::native::file_identity(&executable)?;
            if asset.checksum != format!("sha256:{actual}") {
                return Err(Failure {
                    status: 1,
                    message: None,
                });
            }
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755))?;
        }
        let executable = directory.join(program);
        let usable = asset_identity::valid_name(program.as_bytes())
            && fs::metadata(&executable)
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
        Ok((executable, usable))
    }

    pub fn run_action(args: &[String]) -> Result<()> {
        let [program, pin] = args else {
            return fail("expected install-component-action PROGRAM RECIPE");
        };
        let platform = action_platform_key()?;
        let (executable, usable) =
            install_action_program(program, &fs::read_to_string(pin)?, platform, None)?;
        let (add_path, output) = super::action_output(usable, action_env("ADD_TO_PATH")? == "true");
        if !output {
            return Err(Failure {
                status: 1,
                message: None,
            });
        }
        let append = |key: &str| -> Result<fs::File> {
            Ok(fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(action_env(key)?)?)
        };
        if add_path {
            writeln!(
                append("GITHUB_PATH")?,
                "{}",
                executable.parent().unwrap().display()
            )?;
        }
        writeln!(
            append("GITHUB_OUTPUT")?,
            "executable={}\npin={}",
            executable.display(),
            pin
        )?;
        Ok(())
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Bindings {
        components: Vec<ComponentBinding>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ComponentBinding {
        repository: String,
        owner_id: Option<u64>,
        repo_id: Option<u64>,
        program: String,
        environment: String,
    }

    #[derive(Deserialize)]
    struct Composite {
        runs: CompositeRuns,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct CompositeRuns {
        using: String,
        steps: Vec<CompositeStep>,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum CompositeStep {
        Component(ComponentStep),
        Publish(PublishStep),
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ComponentStep {
        id: String,
        uses: String,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PublishStep {
        shell: String,
        env: BTreeMap<String, String>,
        run: String,
    }

    fn registered_components(bindings: Bindings) -> Result<BTreeMap<String, ComponentBinding>> {
        let mut registry = BTreeMap::new();
        let mut variables = BTreeSet::new();
        for row in bindings.components {
            let repository = row
                .repository
                .strip_prefix("chrono-harness/")
                .ok_or_else(|| format!("unexpected component repository {}", row.repository))?;
            if !asset_identity::valid_name(repository.as_bytes())
                || !asset_identity::valid_name(row.program.as_bytes())
                || !row.environment.starts_with("CHRONO_CI_")
                || !row.environment.ends_with("_EXECUTABLE")
                || !super::component_environment_bytes(row.environment.as_bytes())
                || !variables.insert(row.environment.clone())
            {
                return fail("invalid or duplicate component registration");
            }
            if registry.insert(row.repository.clone(), row).is_some() {
                return fail("duplicate component repository");
            }
        }
        Ok(registry)
    }

    fn fixed_plan<'a>(
        action: &Composite,
        registry: &'a BTreeMap<String, ComponentBinding>,
    ) -> Result<Vec<(&'a ComponentBinding, String)>> {
        let Some((CompositeStep::Publish(publish), components)) = action.runs.steps.split_last()
        else {
            return fail("expected fixed components followed by their environment mapping");
        };
        if action.runs.using != "composite"
            || publish.shell != "bash"
            || components.is_empty()
            || publish.env.len() != components.len()
        {
            return fail("invalid fixed component action structure");
        }
        let mut ids = BTreeSet::new();
        let mut variables = BTreeSet::new();
        let mut expected_writes = BTreeSet::new();
        let mut plan = Vec::new();
        for step in components {
            let CompositeStep::Component(step) = step else {
                return fail("unexpected component step");
            };
            let (repository, oid) = step
                .uses
                .split_once('@')
                .ok_or("missing fixed component revision".to_owned())?;
            let binding = registry
                .get(repository)
                .ok_or_else(|| format!("unregistered component {repository}"))?;
            if !super::fixed_component_identity(step.id.as_bytes(), oid.as_bytes())
                || !ids.insert(&step.id)
                || !variables.insert(&binding.environment)
            {
                return fail("invalid or duplicate fixed component selection");
            }
            let expression = format!("${{{{ steps.{}.outputs.executable }}}}", step.id);
            if publish.env.get(&binding.environment) != Some(&expression) {
                return fail(format!(
                    "unexpected historical binding for {}",
                    binding.environment
                ));
            }
            expected_writes.insert(format!(
                r#"printf '{}=%s\n' "${}" >> "$GITHUB_ENV""#,
                binding.environment, binding.environment
            ));
            plan.push((binding, oid.to_owned()));
        }
        let lines = publish.run.lines().collect::<Vec<_>>();
        if lines.len() != expected_writes.len()
            || !lines.into_iter().all(|line| expected_writes.remove(line))
        {
            return fail("unsupported historical environment publication");
        }
        Ok(plan)
    }

    fn check_component_lock(
        path: &str,
        workflow: &str,
        plan: &[(&ComponentBinding, String)],
    ) -> Result<()> {
        use serde_yaml_ng::Value;
        let lock: Value = serde_yaml_ng::from_slice(&fs::read(path)?)
            .map_err(|_| "invalid GitHub Actions lock".to_owned())?;
        if lock["version"].as_str() != Some("v0.0.3") {
            return fail("unsupported GitHub Actions lock version");
        }
        let uses = lock["workflows"][workflow]
            .as_sequence()
            .ok_or("missing workflow in GitHub Actions lock".to_owned())?;
        for (binding, oid) in plan {
            let key = format!("{}@{oid}", binding.repository);
            let record = &lock["dependencies"][&key];
            let registered = uses
                .iter()
                .filter(|value| value.as_str() == Some(&key))
                .count()
                == 1;
            let identity = match (
                record["owner_id"].as_u64(),
                record["repo_id"].as_u64(),
                binding.owner_id,
                binding.repo_id,
            ) {
                (Some(owner), Some(repo), Some(expected_owner), Some(expected_repo)) => {
                    super::locked_component_repository(owner, repo, expected_owner, expected_repo)
                }
                _ => false,
            };
            if !registered
                || !identity
                || record
                    .get("hostname")
                    .is_some_and(|name| name.as_str() != Some("github.com"))
                || record["commit"]
                    .as_str()
                    .and_then(|value| value.strip_prefix("sha1-"))
                    != Some(oid)
            {
                return fail(format!(
                    "component pin disagrees with the GitHub Actions lock: {}",
                    binding.repository
                ));
            }
        }
        Ok(())
    }

    pub fn run_fixed_components(args: &[String]) -> Result<()> {
        let [
            action_flag,
            action_path,
            bindings_flag,
            bindings_path,
            options @ ..,
        ] = args
        else {
            return fail("expected install-fixed-components --action PATH --bindings PATH");
        };
        if action_flag != "--action" || bindings_flag != "--bindings" {
            return fail("expected --action PATH --bindings PATH");
        }
        let lock = match options {
            [] => None,
            [lock_flag, lock_path, workflow_flag, workflow]
                if lock_flag == "--actions-lock" && workflow_flag == "--workflow" =>
            {
                Some((lock_path, workflow))
            }
            _ => return fail("expected --actions-lock PATH --workflow WORKFLOW"),
        };
        let bytes = match fs::symlink_metadata(action_path) {
            Ok(meta) if meta.is_file() => fs::read(action_path)?,
            Ok(_) => return fail("expected a regular fixed component action file"),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let action: Composite = serde_yaml_ng::from_slice(&bytes).map_err(|e| e.to_string())?;
        let bindings: Bindings =
            serde_json::from_slice(&fs::read(bindings_path)?).map_err(|e| e.to_string())?;
        let registry = registered_components(bindings)?;
        let components = fixed_plan(&action, &registry)?;
        if let Some((path, workflow)) = lock {
            check_component_lock(path, workflow, &components)?;
        }
        let platform = action_platform_key()?;
        let recipes = tempfile::Builder::new()
            .prefix("chrono-component-pins.")
            .tempdir_in(action_env("RUNNER_TEMP")?)?
            .keep();
        let mut published = String::new();
        for (binding, oid) in components {
            let url = format!(
                "https://raw.githubusercontent.com/{}/{oid}/mise.toml",
                binding.repository
            );
            let recipe = recipes.join(format!("{}-{oid}.toml", binding.program));
            checked(
                Command::new("curl")
                    .args([
                        "--disable",
                        "--fail",
                        "--silent",
                        "--show-error",
                        "--location",
                        &url,
                        "--output",
                    ])
                    .arg(&recipe),
                false,
            )?;
            let (executable, usable) = install_action_program(
                &binding.program,
                &fs::read_to_string(recipe)?,
                platform,
                Some(&binding.repository),
            )?;
            if !usable {
                return fail(format!("missing executable {}", binding.program));
            }
            let path = executable
                .to_str()
                .ok_or("invalid component path".to_owned())?;
            if path.contains(['\r', '\n']) {
                return fail("invalid component environment path");
            }
            published.push_str(&format!("{}={path}\n", binding.environment));
        }
        fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(action_env("GITHUB_ENV")?)?
            .write_all(published.as_bytes())?;
        Ok(())
    }

    pub fn run(args: &[String]) -> Result<()> {
        let Some(request) = super::install_request(args) else {
            return fail("expected install-mise --host-root ROOT --request PATH");
        };
        let root = Path::new(request.host).canonicalize()?;
        let request_root = Path::new(request.request_root).canonicalize()?;
        let input = crate::member_path(&request_root, request.member)?;
        let request_bytes = fs::read(&input)?;
        let plan: Plan = serde_json::from_slice(&request_bytes).map_err(|e| e.to_string())?;
        if plan.bind_receipt_inputs && plan.selection != Selection::Receipt {
            return fail("bind_receipt_inputs requires receipt selection.");
        }
        if let Some(startup) = &plan.foreign_startup {
            if crate::member_path(&root, &startup.installed_request)? != input {
                super::check_startup_files(&mut SourceFiles {
                    host: &root,
                    sites: startup.sources.iter(),
                })?;
            }
        }
        if plan.tools.is_empty() {
            checked(
                Command::new("mise").current_dir(&root).arg("install"),
                false,
            )?;
            return Ok(());
        }
        let channel = env::var("CHRONO_TOOL_CHANNEL").ok();
        if let Some(value) = &channel {
            validate_channel(value, &root, &plan)?;
        }
        let selected = if plan.observes_command("platform") {
            let observe = |option| {
                report_error(shell_output(
                    &root,
                    Command::new("uname").arg(option),
                    plan.command_lines.get("platform").copied(),
                    true,
                ))
                .map(|output| {
                    String::from_utf8_lossy(&output.stdout)
                        .trim_end_matches('\n')
                        .to_owned()
                })
                .unwrap_or_default()
            };
            super::install_platform(&observe("-s"), &observe("-m"))
        } else {
            match (env::consts::OS, env::consts::ARCH) {
                ("linux", "x86_64") => super::ActionPlatform::LinuxX64,
                ("macos", "aarch64") => super::ActionPlatform::MacArm64,
                _ => super::ActionPlatform::Unsupported,
            }
        };
        let (platform, machine, other) = match selected {
            super::ActionPlatform::LinuxX64 => ("linux-x64", "linux-x86_64", "macos-arm64"),
            super::ActionPlatform::MacArm64 => ("macos-arm64", "macos-aarch64", "linux-x64"),
            _ => return fail("Unsupported installation platform."),
        };
        let programs = if super::read_registry(
            plan.bind_registered,
            plan.selection == Selection::HostReceipt,
            false,
        ) {
            programs(&root, machine, plan.registry_commands.as_ref())?
        } else {
            Vec::new()
        };
        let config_dir = root.join(".config/mise/conf.d");
        let receipt_inputs = if plan.bind_receipt_inputs {
            Some(ReceiptInputs {
                request_path: input,
                request_sha256: hex::encode(Sha256::digest(&request_bytes)),
                pins: fs::read(config_dir.join("chrono-harness.toml"))?,
            })
        } else {
            None
        };
        let work = ScratchDirectory::create(&root, &plan, &config_dir, ".chrono-install.", "work")?;
        let manifest = work.path().join("mise.toml");
        let mut ignored = env::var_os("MISE_IGNORED_CONFIG_PATHS").unwrap_or_default();
        for name in [
            "zz-chrono-harness-resolved.toml",
            "selected-chrono-harness.toml",
        ] {
            if name == "selected-chrono-harness.toml" && plan.selection == Selection::MiseOverlay {
                continue;
            }
            if !ignored.is_empty() {
                ignored.push(":");
            }
            ignored.push(config_dir.join(name));
        }
        let mut trusted = work.path().as_os_str().to_owned();
        if let Some(other) = env::var_os("MISE_TRUSTED_CONFIG_PATHS").filter(|p| !p.is_empty()) {
            trusted.push(":");
            trusted.push(other);
        }
        let mut installer = Installer {
            root,
            plan: &plan,
            work,
            downloads: None,
            token: None,
            machine,
            platform,
            other,
            channel,
            config_dir,
            ignored,
            trusted,
            environment_exported: false,
            manifest,
            receipt: String::new(),
            receipt_inputs,
            programs,
            selected: Vec::new(),
            verified: BTreeMap::new(),
        };
        let shell_scratch = matches!(&installer.work, ScratchDirectory::Host(_));
        let _traps = if shell_scratch {
            Some(InstallTraps::install()?)
        } else {
            None
        };
        let result = asset_identity::run_transaction(&steps(), &mut installer).map(|_| ());
        let result = command_status(0).and(result);
        if !shell_scratch {
            return result;
        }
        let result = report_error(result);
        installer.file_command(
            "cleanup_work",
            Command::new("rm")
                .args(["-rf", "--"])
                .arg(installer.work.path()),
        )?;
        if let Some(downloads) = &installer.downloads {
            installer.file_command(
                "cleanup_downloads",
                Command::new("rm").args(["-rf", "--"]).arg(downloads.path()),
            )?;
        }
        result
    }
}
