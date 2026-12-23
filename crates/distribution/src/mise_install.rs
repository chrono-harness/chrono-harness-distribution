//! Installation of independent mise HTTP tools selected by a host.
#![allow(unexpected_cfgs)]
#[cfg(not(verus_keep_ghost))]
use verus_builtin_macros::verus;
#[cfg(verus_keep_ghost)]
use vstd::{prelude::*, string::StringSliceAdditionalSpecFns};

#[cfg(verus_keep_ghost)]
use super::{
    hex_digit as component_hex_digit, release_name as spec_component_name,
    valid_hex as component_hex, valid_name as component_name,
};
#[cfg(not(verus_keep_ghost))]
use crate::asset_identity::{valid_hex as component_hex, valid_name as component_name};

verus! {
/// Preserve declaration order and the first failed observation. The returned
/// paths may enter the binding map only once the whole selection succeeded.
pub fn checked_map<'a,T,U,E,F>(items:&'a [T], operation:F) -> (out:Result<Vec<U>,E>)
    where F:Fn(&'a T)->Result<U,E>,
    requires forall|i:int| 0 <= i < items.len() ==> operation.requires((&items[i],)),
    ensures match out {
        Ok(values) => values.len() == items.len()
            && forall|i:int| 0 <= i < items.len() ==> operation.ensures((&items[i],),Ok(#[trigger] values[i])),
        Err(e) => exists|previous:Seq<U>| #![trigger previous.len()]
            previous.len() < items.len() && operation.ensures((&items[previous.len() as int],),Err(e))
            && forall|i:int| 0 <= i < previous.len() ==> operation.ensures((&items[i],),Ok(#[trigger] previous[i])),
    },
{
    let mut values = Vec::new();
    while values.len() < items.len()
        invariant values.len() <= items.len(),
            forall|i:int| 0 <= i < items.len() ==> operation.requires((&items[i],)),
            forall|i:int| 0 <= i < values.len() ==> operation.ensures((&items[i],),Ok(#[trigger] values[i])),
        decreases items.len()-values.len(),
    {
        let n = values.len();
        match operation(&items[n]) {
            Ok(value) => values.push(value),
            Err(error) => {
                assert(operation.ensures((&items[values@.len() as int],),Err(error)));
                return Err(error);
            }
        }
    }
    Ok(values)
}

pub fn fixed_args(args:&[String]) -> (out:Result<bool,&'static str>)
    ensures out == if args.len() < 4 { Err("expected install-fixed-components --action PATH --bindings PATH") }
        else if args[0]@ != "--action"@ || args[2]@ != "--bindings"@ { Err("expected --action PATH --bindings PATH") }
        else if args.len() == 4 { Ok(false) }
        else if args.len() == 8 && args[4]@ == "--actions-lock"@ && args[6]@ == "--workflow"@ { Ok(true) }
        else { Err("expected --actions-lock PATH --workflow WORKFLOW") },
{
    if args.len() < 4 { Err("expected install-fixed-components --action PATH --bindings PATH") }
    else if args[0].as_str() != "--action" || args[2].as_str() != "--bindings" { Err("expected --action PATH --bindings PATH") }
    else if args.len() == 4 { Ok(false) }
    else if args.len() == 8 && args[4].as_str() == "--actions-lock" && args[6].as_str() == "--workflow" { Ok(true) }
    else { Err("expected --actions-lock PATH --workflow WORKFLOW") }
}

pub fn component_asset(parts:Option<(&[u8],&[u8])>, digest:Option<&[u8]>, fresh:bool)
    -> (valid:bool)
    ensures valid == (fresh && (parts matches Some((tag,file)) && spec_component_name(tag@) && spec_component_name(file@))
        && (digest matches Some(bytes) && bytes.len() == 64
            && forall|i:int| 0 <= i < bytes.len() ==> component_hex_digit(#[trigger] bytes[i]))),
{
    match (parts,digest) {
        (Some((tag,file)),Some(hash)) => fresh && component_name(tag) && component_name(file) && component_hex(hash,64),
        _ => false,
    }
}

enum ToolError { Name, Platform, Repository, Asset }

/// A plain Action uses its own recipe. A historical replay additionally
/// requires a matching repository and a valid, fresh component asset.
fn append_tool<'a,T>(selected: &mut Vec<(&'a str, T)>, name: &'a str,
    asset: Option<T>, registered: bool, release: Option<bool>) -> (out: Result<(), ToolError>)
    ensures
        if !spec_component_name(name.spec_bytes()) { out matches Err(ToolError::Name) }
        else if asset is None { out matches Err(ToolError::Platform) }
        else if registered && release is None { out matches Err(ToolError::Repository) }
        else if registered && release == Some(false) { out matches Err(ToolError::Asset) }
        else { out is Ok },
        if out is Ok {
            asset is Some && final(selected)@ == old(selected)@.push((name,asset.unwrap()))
        } else { final(selected)@ == old(selected)@ },
{
    if !component_name(name.as_bytes()) { return Err(ToolError::Name); }
    let Some(value) = asset else { return Err(ToolError::Platform); };
    if registered {
        match release {
            None => return Err(ToolError::Repository),
            Some(false) => return Err(ToolError::Asset),
            Some(true) => (),
        }
    }
    selected.push((name,value));
    Ok(())
}

pub fn output_binding(expression:Option<&String>, expected:&String) -> (valid:bool)
    ensures valid == (expression matches Some(s) && s@ == expected@),
{ match expression { Some(s) => s.as_str() == expected.as_str(), None => false } }

/// Every expected environment write must occur exactly once, in any order.
/// match_environment counts the declared lines still absent from the script.
pub fn published_environment(lines:usize, expected:usize, remaining:usize) -> (valid:bool)
    ensures valid == (lines == expected && remaining == 0),
{ lines == expected && remaining == 0 }

/// The final step alone publishes. A missing or misplaced publisher cannot
/// be replaced by an earlier step with the same shape.
fn publication_step<'a,T,P,F:Fn(&'a T)->Option<&'a P>>(steps:&'a [T], read:F)
    -> (out:Option<(&'a P,&'a [T])>)
    requires steps.len() > 0 ==> read.requires((&steps[steps.len()-1],)),
    ensures if steps.len() == 0 { out is None } else { match out {
        None => read.ensures((&steps[steps.len()-1],),None::<&P>),
        Some((publisher,prefix)) => prefix@ == steps@.drop_last()
            && read.ensures((&steps[steps.len()-1],),Some(publisher)),
    }},
{
    if steps.is_empty() { return None; }
    let n = steps.len()-1;
    let publisher = read(&steps[n])?;
    Some((publisher,steps.split_at(n).0))
}

pub open spec fn environment_line(variable:Seq<char>) -> Seq<char> {
    "printf '"@ + variable + "=%s\\n' \"$"@ + variable + "\" >> \"$GITHUB_ENV\""@
}

/// Keep the same order and cardinality for the selected pins and their declarations.
fn record_component<T>(plan:&mut Vec<T>, expected:&mut Vec<String>, item:T, variable:&str)
    ensures final(plan)@ == old(plan)@.push(item),
        final(expected).len() == old(expected).len()+1,
        final(expected)@.drop_last() == old(expected)@,
        final(expected)@.last()@ == environment_line(variable@),
{
    let mut line = "printf '".to_string();
    line.push_str(variable);
    line.push_str("=%s\\n' \"$");
    line.push_str(variable);
    line.push_str("\" >> \"$GITHUB_ENV\"");
    expected.push(line);
    plan.push(item);
    assert(expected@.drop_last() =~= old(expected)@);
}

pub open spec fn pending_lines(expected:Set<Seq<char>>, lines:Seq<&str>) -> Set<Seq<char>>
    decreases lines.len(),
{
    if lines.len() == 0 { expected }
    else { pending_lines(expected,lines.drop_last()).remove(lines.last()@) }
}

/// Every distinct expected line must be consumed. A duplicate cannot stand
/// in for another line, and a complete set with extra lines is also rejected.
pub fn match_environment<'a>(expected:&'a [String], lines:&[&'a str]) -> (ok:bool)
    requires vstd::laws_cmp::obeys_cmp::<&str>(), vstd::laws_cmp::obeys_cmp_deep_eq::<&str>(),
    ensures ({
        let required = expected@.map_values(|s:String| s@).to_set();
        ok == (required.len() == expected.len() && lines.len() == expected.len()
            && pending_lines(required,lines@).len() == 0)
    }),
{
    let mut pending = std::collections::BTreeSet::new();
    let mut count = 0usize;
    assert(pending.deep_view() =~= Set::<Seq<char>>::empty());
    for i in 0..expected.len()
        invariant vstd::laws_cmp::obeys_cmp::<&str>(), vstd::laws_cmp::obeys_cmp_deep_eq::<&str>(),
            vstd::std_specs::btree::btree_set_inv(&pending),
            pending.deep_view() == expected@.take(i as int).map_values(|s:String| s@).to_set(),
            count == pending.deep_view().len(), count <= i,
    {
        let name = expected[i].as_str();
        if pending.insert(name) { count += 1; }
        proof {
            let before = expected@.take(i as int).map_values(|s:String| s@);
            let after = expected@.take(i+1).map_values(|s:String| s@);
            assert(after =~= before.push(name@));
            assert forall|key:Seq<char>| after.to_set().contains(key)
                == before.to_set().insert(name@).contains(key) by {
                if after.contains(key) {
                    let j = choose|j:int| 0 <= j < after.len() && after[j] == key;
                    if j < i { assert(before[j] == key); }
                }
                if before.contains(key) {
                    let j = choose|j:int| 0 <= j < before.len() && before[j] == key;
                    assert(after[j] == key);
                }
                assert(after[i as int] == name@);
            }
        }
    }
    assert(expected@.take(expected.len() as int) =~= expected@);
    if count != expected.len() { return false; }
    let ghost required = pending.deep_view();
    for i in 0..lines.len()
        invariant vstd::laws_cmp::obeys_cmp::<&str>(), vstd::laws_cmp::obeys_cmp_deep_eq::<&str>(),
            vstd::std_specs::btree::btree_set_inv(&pending),
            pending.deep_view() == pending_lines(required,lines@.take(i as int)),
            count == pending.deep_view().len(),
    {
        if pending.remove(&lines[i]) { count -= 1; }
        assert(lines@.take(i+1).drop_last() =~= lines@.take(i as int));
        assert(lines@.take(i+1).last() == lines[i as int]);
    }
    assert(lines@.take(lines.len() as int) =~= lines@);
    published_environment(lines.len(),expected.len(),count)
}

/// Each install returns the environment row for exactly one selected component.
/// The final call records one append request. The filesystem may split writes.
pub trait FixedInstall<T,E> {
    spec fn installs(&self) -> Seq<(T,Result<String,E>)>;
    spec fn writes(&self) -> Seq<(Seq<char>,Result<(),E>)>;
    fn install_one(&mut self, item:&T) -> (out:Result<String,E>)
        ensures final(self).installs() == old(self).installs().push((*item,out)),
            final(self).writes() == old(self).writes();
    fn append_rows(&mut self, rows:&str) -> (out:Result<(),E>)
        ensures final(self).writes() == old(self).writes().push((rows@,out)),
            final(self).installs() == old(self).installs();
}

pub open spec fn installed_rows<T,E>(log:Seq<(T,Result<String,E>)>) -> Seq<char>
    decreases log.len(),
{
    if log.len() == 0 { Seq::empty() }
    else { installed_rows(log.drop_last()) + match log.last().1 { Ok(line) => line@, Err(_) => Seq::empty() } }
}

pub fn install_fixed_plan<T,E,I:FixedInstall<T,E>>(io:&mut I, items:&[T]) -> (result:Result<(),E>)
    requires old(io).installs().len() == 0, old(io).writes().len() == 0, items.len() > 0,
    ensures ({
        let log = final(io).installs();
        let writes = final(io).writes();
        &&& 0 < log.len() <= items.len()
        &&& forall|j:int| 0 <= j < log.len() ==> (#[trigger] log[j]).0 == items[j]
            && (j+1 < log.len() ==> log[j].1 is Ok)
        &&& match log.last().1 {
            Err(error) => writes.len() == 0 && result == Err::<(),E>(error),
            Ok(_) => log.len() == items.len() && writes == seq![(installed_rows(log),result)],
        }
    }),
{
    let mut rows = String::new();
    for i in 0..items.len()
        invariant items.len() > 0, io.installs().len() == i, io.writes().len() == 0,
            installed_rows(io.installs()) == rows@,
            forall|j:int| 0 <= j < i ==> (#[trigger] io.installs()[j]).0 == items[j] && io.installs()[j].1 is Ok,
    {
        let ghost prior = io.installs();
        let next = io.install_one(&items[i]);
        assert(io.installs().drop_last() =~= prior);
        assert(io.installs().last() == (items[i as int],next));
        assert forall|j:int| 0 <= j <= i implies (#[trigger] io.installs()[j]).0 == items[j]
            && (j < i ==> io.installs()[j].1 is Ok) by {
            if j < i { assert(io.installs()[j] == prior[j]); }
        }
        let line = next?;
        rows.push_str(line.as_str());
        assert(installed_rows(io.installs()) == rows@);
    }
    assert(io.installs()[items.len()-1].1 is Ok);
    let result = io.append_rows(rows.as_str());
    assert(io.writes() =~= seq![(rows@,result)]);
    result
}

fn component_row(usable:bool, program:&str, variable:&str, path:Option<&str>)
    -> (out:Result<String,Failure>)
    ensures if !usable {
        out matches Err(e) && e.status == 1 && (e.message matches Some(s)
            && s@ == "missing executable "@ + program@)
    } else { match path {
        None => out matches Err(e) && e.status == 1 && (e.message matches Some(s)
            && s@ == "invalid component path"@),
        Some(p) => if forall|i:int| 0 <= i < p.spec_bytes().len() ==>
            permitted(TextKind::Output,#[trigger] p.spec_bytes()[i]) {
                out matches Ok(line) && line@ == variable@ + "="@ + p@ + "\n"@
            } else { out matches Err(e) && e.status == 1 && (e.message matches Some(s)
                && s@ == "invalid component environment path"@) },
    }},
{
    if !usable {
        let mut message = "missing executable ".to_string();
        message.push_str(program);
        return Err(diagnostic(message));
    }
    let Some(p) = path else { return Err(diagnostic("invalid component path".to_string())); };
    if !permitted_text(TextKind::Output,p.as_bytes()) {
        return Err(diagnostic("invalid component environment path".to_string()));
    }
    let mut line = variable.to_string();
    line.push_str("=");
    line.push_str(p);
    line.push_str("\n");
    Ok(line)
}

pub fn selected_executable(name:&[u8], regular:bool, executable:bool) -> (valid:bool)
    ensures valid == (spec_component_name(name@) && regular && executable),
{ component_name(name) && regular && executable }

pub fn local_source(properties:Option<(&str,&str,&str)>, command:&str, linux:bool, mac:bool) -> (valid:bool)
    ensures valid == (linux && mac && (properties matches Some((version,bin,selected))
        && bin@ == command@ && selected@ == version@)),
{
    match properties {
        Some((version,bin,selected)) => exact_tool(command,bin,selected,version) && linux && mac,
        None => false,
    }
}

/// A failure from installing specific tools must prevent the remaining install.
pub fn install_commands<E,A,B>(count:usize, selected:A, remaining:B) -> (out: Result<(),E>)
    where A:FnOnce()->Result<(),E>, B:FnOnce()->Result<(),E>,
    requires count > 0 ==> selected.requires(()), remaining.requires(()),
    ensures if count == 0 { remaining.ensures((),out) }
        else { (out is Err && selected.ensures((),out))
            || (selected.ensures((),Ok(())) && remaining.ensures((),out)) },
{
    if count > 0 { selected()?; }
    remaining()
}

pub fn validates_request(bind:bool, receipt:bool) -> (ok:bool)
    ensures ok == (!bind || receipt),
{ !bind || receipt }

pub fn installation_platform(os:&str, arch:&str) -> (out:ActionPlatform)
    ensures out == if os@ == "linux"@ && arch@ == "x86_64"@ {ActionPlatform::LinuxX64}
        else if os@ == "macos"@ && arch@ == "aarch64"@ {ActionPlatform::MacArm64}
        else {ActionPlatform::Unsupported},
{
    proof { reveal_strlit("linux"); reveal_strlit("macos"); }
    if os == "linux" && arch == "x86_64" {ActionPlatform::LinuxX64}
    else if os == "macos" && arch == "aarch64" {ActionPlatform::MacArm64}
    else {ActionPlatform::Unsupported}
}

pub enum Binding<'a,T> { Recorded, Search, Verified(&'a T), Which }

pub fn binding<'a,T>(recorded:bool, name:&str, overlay:bool, record_mise:bool, verified:Option<&'a T>)
    -> (out: Binding<'a,T>)
    ensures if recorded { out is Recorded }
        else if name@ == "mise"@ && overlay && !record_mise { out is Search }
        else { match verified { Some(p) => out == Binding::Verified(p), None => out is Which } },
{
    if recorded { Binding::Recorded }
    else if name == "mise" && overlay && !record_mise { Binding::Search }
    else { match verified { Some(p) => Binding::Verified(p), None => Binding::Which } }
}

pub fn executable_name(bytes:&[u8]) -> (ok:bool)
    ensures ok == (bytes.len() > 0 && bytes@ != seq![46u8] && bytes@ != seq![46u8,46u8]
        && forall|i:int| 0 <= i < bytes.len() ==> #[trigger] bytes[i] != 47),
{
    assert((bytes@ == seq![46u8]) == (bytes.len() == 1 && bytes[0] == 46)) by {
        if bytes.len() == 1 && bytes[0] == 46 { assert(bytes@ =~= seq![46u8]); }
    }
    assert((bytes@ == seq![46u8,46u8]) == (bytes.len() == 2 && bytes[0] == 46 && bytes[1] == 46)) by {
        if bytes.len() == 2 && bytes[0] == 46 && bytes[1] == 46 { assert(bytes@ =~= seq![46u8,46u8]); }
    }
    if !registry_segment(bytes) { return false; }
    let mut i = 0;
    while i < bytes.len()
        invariant i <= bytes.len(), forall|j:int| 0 <= j < i ==> #[trigger] bytes[j] != 47,
        decreases bytes.len()-i,
    {
        if bytes[i] == 47 { return false; }
        i += 1;
    }
    true
}

/// A raw line without the prefix is unchanged by the shell's prefix removal.
/// The structured registry instead omits that entry.
pub fn program_offset(path:&str) -> (offset:Option<usize>)
    ensures ({
        let prefix = ".chrono-harness/bin/".spec_bytes();
        offset == if prefix.is_prefix_of(path.spec_bytes()) {
            Some(prefix.len() as usize)
        } else { None }
    }),
{
    let prefix = ".chrono-harness/bin/".as_bytes();
    if registered_prefix(path.as_bytes(), prefix) { Some(prefix.len()) } else { None }
}

/// Direct and command-based bindings use the same resolved path. A failed
/// lookup supplies the failure without invoking either link operation.
pub fn bind_path<P,E,A,B>(path: Result<P,E>, declared: bool, host: A, direct: B)
    -> (out: Result<(),E>)
    where A:FnOnce(P)->Result<(),E>, B:FnOnce(P)->Result<(),E>,
    requires path matches Ok(p) ==> if declared { host.requires((p,)) } else { direct.requires((p,)) },
    ensures match path {
        Err(e) => out == Err::<(),E>(e),
        Ok(p) => if declared { host.ensures((p,),out) } else { direct.ensures((p,),out) },
    },
{
    command_path(declared, path?, host, direct)
}

pub enum BindError { Invalid, Occupied }

/// Probe a binding target only after the command is one valid segment.
/// Existing symlinks are replaceable. Ordinary files and directories are not.
pub fn bind_target<F:FnOnce()->Option<bool>>(name:&[u8], link:F) -> (out:Result<(),BindError>)
    requires link.requires(()),
    ensures if name.len() == 0 || name@ == seq![46u8] || name@ == seq![46u8,46u8] || name@.contains(47u8) {
        out matches Err(BindError::Invalid)
    } else {
        exists|seen:Option<bool>| #[trigger] link.ensures((),seen)
            && if seen == Some(false) { out matches Err(BindError::Occupied) } else { out is Ok }
    },
{
    if !executable_name(name) { return Err(BindError::Invalid); }
    let seen = link();
    assert(link.ensures((),seen));
    match seen { Some(false) => Err(BindError::Occupied), _ => Ok(()) }
}

pub enum Publish { RemoveOverlay, WriteOverlay, RemoveReceipt, WriteReceipt }

pub fn publication(overlay_size:Option<u64>, empty:bool) -> (out:Publish)
    ensures out == match overlay_size {
        Some(size) => if size == 0 { Publish::RemoveOverlay } else { Publish::WriteOverlay },
        None => if empty { Publish::RemoveReceipt } else { Publish::WriteReceipt },
    },
{
    match overlay_size {
        Some(0) => Publish::RemoveOverlay,
        Some(_) => Publish::WriteOverlay,
        None if empty => Publish::RemoveReceipt,
        None => Publish::WriteReceipt,
    }
}

/// An overlay is itself the live projection. Only a successful receipt
/// operation may remove that projection, and cleanup errors still matter.
fn publish_selected<E, A, C>(choice: Publish, apply: A, clear: C) -> (out: Result<(),E>)
    where A: FnOnce(Publish) -> Result<(),E>, C: FnOnce() -> Result<(),E>,
    requires apply.requires((choice,)),
        (choice is RemoveReceipt || choice is WriteReceipt) ==> clear.requires(()),
    ensures if choice is RemoveOverlay || choice is WriteOverlay {
        apply.ensures((choice,),out)
    } else {
        (out is Err && apply.ensures((choice,),out))
            || (apply.ensures((choice,),Ok(())) && clear.ensures((),out))
    },
{
    let receipt = matches!(choice, Publish::RemoveReceipt | Publish::WriteReceipt);
    apply(choice)?;
    if receipt { clear()?; }
    Ok(())
}

pub fn selection_group(versions:bool, bytes:&[u8]) -> (group:Option<u8>)
    ensures group == if versions { None } else if bytes.len() == 0 || bytes[0] != 46 { Some(0u8) }
        else if bytes.len() > 1 && bytes[1] == 46 { Some(2u8) } else { Some(1u8) },
{
    if versions { None }
    else if bytes.is_empty() || bytes[0] != 46 { Some(0) }
    else if bytes.len() > 1 && bytes[1] == 46 { Some(2) }
    else { Some(1) }
}

/// Preserve the shell's three glob groups. The adapter compares native
/// filenames without converting them to text. None is the allowed receipt.
fn first_unexpected<T>(prior:Option<(u8,T)>, group:Option<u8>, name:T, earlier:bool)
    -> (out:Option<(u8,T)>)
    ensures out == match group {
        None => prior,
        Some(g) => match prior {
            None => Some((g,name)),
            Some((p,_)) => if g < p || (g == p && earlier) { Some((g,name)) } else { prior },
        },
    },
{
    let Some(g) = group else { return prior };
    if let Some((p,_)) = &prior {
        if *p < g || (*p == g && !earlier) { return prior; }
    }
    Some((g,name))
}

#[derive(Copy,Clone)]
enum Target { Config, State, Selection, Legacy, Versions }

/// Only receipt mode may visit the state directory. An earlier type error
/// has priority over errors in children and over unexpected directory entries.
fn check_targets<E,F:Fn(Target,bool)->Result<(),E>>(overlay:bool, check:F)
    -> (scan:Result<bool,E>)
    requires forall|t:Target,d:bool| check.requires((t,d)),
    ensures if overlay {
        match scan {
            Ok(read) => !read && check.ensures((Target::Legacy,false),Ok(())),
            Err(e) => check.ensures((Target::Legacy,false),Err(e)),
        }
    } else {
        let a = check.ensures((Target::Config,true),Ok(()));
        let b = check.ensures((Target::State,true),Ok(()));
        let c = check.ensures((Target::Selection,true),Ok(()));
        let d = check.ensures((Target::Legacy,false),Ok(()));
        match scan {
            Ok(read) => read && a && b && c && d && check.ensures((Target::Versions,false),Ok(())),
            Err(e) => check.ensures((Target::Config,true),Err(e))
                || (a && check.ensures((Target::State,true),Err(e)))
                || (a && b && check.ensures((Target::Selection,true),Err(e)))
                || (a && b && c && check.ensures((Target::Legacy,false),Err(e)))
                || (a && b && c && d && check.ensures((Target::Versions,false),Err(e))),
        }
    },
{
    if !overlay {
        check(Target::Config,true)?;
        check(Target::State,true)?;
        check(Target::Selection,true)?;
    }
    check(Target::Legacy,false)?;
    if !overlay { check(Target::Versions,false)?; }
    Ok(!overlay)
}

/// Credentials require printable ASCII. Host selectors allow spaces and UTF-8.
/// Environment output permits everything except line terminators.
#[derive(Clone, Copy)]
pub enum TextKind { Credential, Selector, Output }

pub open spec fn permitted(kind:TextKind, b:u8) -> bool {
    match kind {
        TextKind::Credential => 33 <= b <= 126,
        TextKind::Selector => 32 <= b && b != 127,
        TextKind::Output => b != 10 && b != 13,
    }
}

pub fn permitted_text(kind:TextKind, bytes:&[u8]) -> (ok:bool)
    ensures ok == ((kind is Output || bytes.len() > 0)
        && forall|i:int| 0 <= i < bytes.len() ==> permitted(kind, #[trigger] bytes[i])),
{
    let mut i = 0;
    while i < bytes.len()
        invariant i <= bytes.len(), forall|j:int| 0 <= j < i ==> permitted(kind, #[trigger] bytes[j]),
        decreases bytes.len() - i,
    {
        let b = bytes[i];
        let allowed = match kind {
            TextKind::Credential => b >= 33 && b <= 126,
            TextKind::Selector => b >= 32 && b != 127,
            TextKind::Output => b != 10 && b != 13,
        };
        if !allowed { return false; }
        i += 1;
    }
    match kind { TextKind::Output => true, _ => !bytes.is_empty() }
}

/// Only an observed NotFound may be treated as an absent optional resource.
pub fn optional_observation<T,E>(observed:Result<T,(bool,E)>) -> (out:Result<Option<T>,E>)
    ensures out == match observed {
        Ok(value) => Ok::<Option<T>,E>(Some(value)),
        Err((missing,e)) => if missing { Ok(None) } else { Err(e) },
    },
{
    match observed {
        Ok(value) => Ok(Some(value)),
        Err((true,_)) => Ok(None),
        Err((false,e)) => Err(e),
    }
}

/// Empty means the installer must query the login. A malformed, nonempty
/// override still wins selection and must fail validation without fallback.
fn environment_credential<'a>(github: &'a [u8], gh: &'a [u8]) -> (out: &'a [u8])
    ensures out@ == if github.len() > 0 { github@ } else { gh@ },
{
    if github.is_empty() { gh } else { github }
}

/// Exit 1 denotes no login. Other failures, including a signal, must stop
/// resolution even if the process printed a plausible value before failing.
fn login_credential(code: Option<i32>, output: &[u8])
    -> (out: Result<Option<&[u8]>, &'static str>)
    ensures match code {
        Some(1) => out == Ok::<Option<&[u8]>, &'static str>(None),
        Some(0) => {
            let n = output@.len();
            let end = if n >= 2 && output[n-2] == 13 && output[n-1] == 10 { n-2 }
                else if n >= 1 && output[n-1] == 10 { n-1 } else { n as int };
            out matches Ok(Some(token)) && token@ == output@.take(end)
        },
        _ => out == Err::<Option<&[u8]>, &'static str>("Unable to query gh login for github.com"),
    },
{
    match code {
        Some(1) => Ok(None),
        Some(0) => {
            let mut end = output.len();
            if end > 0 && output[end-1] == 10 {
                end -= 1;
                if end > 0 && output[end-1] == 13 { end -= 1; }
            }
            Ok(Some(output.split_at(end).0))
        },
        _ => Err("Unable to query gh login for github.com"),
    }
}

fn checked_credential(bytes: &[u8]) -> (out: Result<&[u8], &'static str>)
    ensures if bytes.len() > 0 && (forall|i:int| 0 <= i < bytes.len() ==>
            33 <= #[trigger] bytes[i] <= 126) {
        out == Ok::<&[u8], &'static str>(bytes)
    } else { out == Err::<&[u8], &'static str>("Invalid GitHub credential") },
{
    if permitted_text(TextKind::Credential, bytes) { Ok(bytes) }
    else { Err("Invalid GitHub credential") }
}

pub enum Registry { Single, Platform, Unsupported }

pub fn registry(schema:Option<&str>) -> (out:Registry)
    ensures match schema {
        None => out is Single,
        Some(s) => if s@ == "chrono-git-configs/v1"@ { out is Platform }
            else if "chrono-git-configs/".spec_bytes().is_prefix_of(s.spec_bytes()) { out is Unsupported }
            else { out is Single },
    },
{
    let Some(s) = schema else { return Registry::Single; };
    let prefix = "chrono-git-configs/".as_bytes();
    if s == "chrono-git-configs/v1" { Registry::Platform }
    else if registered_prefix(s.as_bytes(), prefix) { Registry::Unsupported }
    else { Registry::Single }
}

pub fn selected_checksums<'a>(platform:&str, current:&'a String, other:&'a String)
    -> (out:(&'a String,&'a String))
    ensures out == if platform@ == "linux-x64"@ { (current,other) } else { (other,current) },
{ if platform == "linux-x64" { (current,other) } else { (other,current) } }

pub fn receipt_line(overlay: bool, selector:&str) -> (record:bool)
    ensures record == (!overlay && selector@ != "pinned"@),
{ !overlay && selector != "pinned" }

/// The same platform selects the resolver asset, the installer checksum
/// and the second platform to query for a portable receipt.
fn install_targets(target:ActionPlatform)
    -> (out:Option<(&'static str,&'static str,&'static str)>)
    ensures out == match target {
        ActionPlatform::LinuxX64 => Some(("linux-x64","linux-x86_64","macos-arm64")),
        ActionPlatform::MacArm64 => Some(("macos-arm64","macos-aarch64","linux-x64")),
        _ => None,
    },
{
    match target {
        ActionPlatform::LinuxX64 => Some(("linux-x64","linux-x86_64","macos-arm64")),
        ActionPlatform::MacArm64 => Some(("macos-arm64","macos-aarch64","linux-x64")),
        _ => None,
    }
}

fn claim_receipt_key<'a>(keys:&mut std::collections::BTreeSet<&'a str>, name:&'a str, stamped:bool)
    -> (accepted:bool)
    requires vstd::laws_cmp::obeys_cmp::<&str>(), vstd::laws_cmp::obeys_cmp_deep_eq::<&str>(),
        vstd::std_specs::btree::btree_set_inv(old(keys)),
    ensures accepted == (!old(keys).deep_view().contains(name@)
        && (!stamped || (name@ != "_chrono_pins_sha256"@ && name@ != "_chrono_request_sha256"@))),
        final(keys).deep_view() == if accepted { old(keys).deep_view().insert(name@) }
            else { old(keys).deep_view() },
{
    if stamped && (name == "_chrono_pins_sha256" || name == "_chrono_request_sha256") {
        return false;
    }
    keys.insert(name)
}

/// Only valid component names reach this point. A dot denotes a literal
/// character in a command name, never a nested TOML table.
fn receipt_key(name:&str) -> (key:String)
    ensures key@ == if name.spec_bytes().contains(46u8) { "\""@ + name@ + "\""@ } else { name@ },
{
    let bytes=name.as_bytes();
    for i in 0..bytes.len()
        invariant bytes@ == name.spec_bytes(),
            forall|j:int| 0 <= j < i ==> #[trigger] bytes[j] != 46,
    {
        if bytes[i] == 46 {
            assert(bytes@.contains(46u8));
            let mut key="\"".to_string();
            key.push_str(name);
            key.push_str("\"");
            return key;
        }
    }
    name.to_string()
}

struct Selected {
    name: String,
    version: String,
    expected: String,
}

spec fn selection_row(name:&str, version:String, linux:String, mac:String) -> Seq<char> {
    let key = if name.spec_bytes().contains(46u8) { "\""@ + name@ + "\""@ } else { name@ };
    key + " = [\""@ + version@ + "\", \""@ + linux@ + "\", \""@ + mac@ + "\"]\n"@
}

/// Read exactly the fields needed by this selection. Return the first
/// failed observation before staging any part of the entry.
fn read_selection<'a,E,F:Fn(Option<&'a str>)->Result<String,E>>(
    name:&str, platform:&'a str, other:&'a str, record:bool, read:F)
    -> (out:Result<(Selected,Option<String>),E>)
    requires read.requires((None,)), read.requires((Some(platform),)),
        record ==> read.requires((Some(other),)),
    ensures match out {
        Ok((tool,row)) => tool.name@ == name@ && read.ensures((None,),Ok(tool.version))
            && read.ensures((Some(platform),),Ok(tool.expected)) && match row {
                None => !record,
                Some(text) => record && exists|second:String|
                    #[trigger] read.ensures((Some(other),),Ok(second))
                    && text@ == if platform@ == "linux-x64"@ {
                        selection_row(name,tool.version,tool.expected,second)
                    } else { selection_row(name,tool.version,second,tool.expected) },
            },
        Err(e) => read.ensures((None,),Err(e)) || ((exists|v:String| #[trigger] read.ensures((None,),Ok(v)))
            && (read.ensures((Some(platform),),Err(e)) || (record
                && (exists|c:String| #[trigger] read.ensures((Some(platform),),Ok(c)))
                && read.ensures((Some(other),),Err(e))))),
    },
{
    let version=read(None)?;
    assert(read.ensures((None,),Ok(version)));
    let expected=read(Some(platform))?;
    assert(read.ensures((Some(platform),),Ok(expected)));
    let row=if record {
        let second=read(Some(other))?;
        assert(read.ensures((Some(other),),Ok(second)));
        let (linux,mac)=selected_checksums(platform,&expected,&second);
        let mut line=receipt_key(name);
        line.push_str(" = [\"");
        line.push_str(&version);
        line.push_str("\", \"");
        line.push_str(linux);
        line.push_str("\", \"");
        line.push_str(mac);
        line.push_str("\"]\n");
        Some(line)
    } else { None };
    Ok((Selected{name:name.to_string(),version,expected},row))
}

fn append_selection(selected:&mut Vec<Selected>, receipt:&mut String, tool:Selected, row:Option<String>)
    ensures final(selected)@ == old(selected)@.push(tool),
        final(receipt)@ == match row { Some(line) => old(receipt)@ + line@, None => old(receipt)@ },
{
    if let Some(line)=row { receipt.push_str(&line); }
    selected.push(tool);
}

pub fn collect_fixed_table(disabled: bool, overridden:bool, declared: bool) -> (read:bool)
    ensures read == (declared && !disabled && !overridden),
{ !disabled && !overridden && declared }

pub enum PageSource { Cached, Host, Resolver }

/// Neither validated component can contain '@' or a path separator.
/// Reuse is scoped to this owner and repository within one installation.
pub fn page_directory(owner:&str,repo:&str) -> (key:Option<String>)
    ensures key.is_some() == (spec_component_name(owner.spec_bytes())
            && spec_component_name(repo.spec_bytes())),
        key matches Some(text) ==> text@ == owner@ + "@"@ + repo@,
{
    if !component_name(owner.as_bytes()) || !component_name(repo.as_bytes()) {
        return None;
    }
    let mut text=owner.to_string();
    text.push_str("@");
    text.push_str(repo);
    Some(text)
}

/// Only a verified resolver can reach login and permission setup.
pub fn prepare_seed<T,E,D,V,L,M>(download:D, verify:V, login:L, mode:M) -> (out:Result<T,E>)
    where D:FnOnce()->Result<(),E>, V:FnOnce()->Result<(),E>,
        L:FnOnce()->Result<T,E>, M:FnOnce()->Result<(),E>,
    requires download.requires(()), verify.requires(()), login.requires(()), mode.requires(()),
    ensures match out {
        Ok(t) => download.ensures((),Ok(())) && verify.ensures((),Ok(()))
            && login.ensures((),Ok(t)) && mode.ensures((),Ok(())),
        Err(e) => download.ensures((),Err(e)) || (download.ensures((),Ok(()))
            && (verify.ensures((),Err(e)) || (verify.ensures((),Ok(()))
                && (login.ensures((),Err(e)) || (mode.ensures((),Err(e))
                    && exists|t:T| #[trigger] login.ensures((),Ok(t))))))),
    },
{
    download()?;
    verify()?;
    let token=login()?;
    assert(login.ensures((),Ok(token)));
    mode()?;
    Ok(token)
}

/// Keep the first download failure and never read partial page data.
pub fn page_inputs<T,E,H,R,I>(cached:bool, observed:bool, host:H, resolver:R, inputs:I)
    -> (out:Result<T,E>)
    where H:FnOnce()->Result<(),E>, R:FnOnce()->Result<(),E>, I:FnOnce()->Result<T,E>,
    requires host.requires(()), resolver.requires(()), inputs.requires(()),
    ensures if cached { inputs.ensures((),out) } else if observed {
        (out matches Err(e) && host.ensures((),Err(e)))
            || (host.ensures((),Ok(())) && inputs.ensures((),out))
    } else {
        (out matches Err(e) && resolver.ensures((),Err(e)))
            || (resolver.ensures((),Ok(())) && inputs.ensures((),out))
    },
{
    match page_source(cached,observed) {
        PageSource::Cached => (),
        PageSource::Host => host()?,
        PageSource::Resolver => resolver()?,
    }
    inputs()
}

/// Only the selected resolver's complete output may reach its append step.
pub fn write_recipe<C,P,T,E,R,S,F,A>(refresh:bool, command:C, plain:R, sed:S, fresh:F, append:A)
    -> (out:Result<(),E>)
    where R:FnOnce(C)->Result<P,E>, S:FnOnce(P)->Result<(),E>,
        F:FnOnce(C)->Result<T,E>, A:FnOnce(T)->Result<(),E>,
    requires plain.requires((command,)), fresh.requires((command,)),
        forall|p:P| #[trigger] plain.ensures((command,),Ok(p)) ==> sed.requires((p,)),
        forall|t:T| #[trigger] fresh.ensures((command,),Ok(t)) ==> append.requires((t,)),
    ensures if refresh {
        (out matches Err(e) && plain.ensures((command,),Err(e)))
        || exists|p:P| #[trigger] plain.ensures((command,),Ok(p)) && sed.ensures((p,),out)
    } else {
        (out matches Err(e) && fresh.ensures((command,),Err(e)))
        || exists|t:T| #[trigger] fresh.ensures((command,),Ok(t)) && append.ensures((t,),out)
    },
{
    if refresh {
        let p = plain(command)?;
        assert(plain.ensures((command,),Ok(p)));
        sed(p)
    } else {
        let t = fresh(command)?;
        assert(fresh.ensures((command,),Ok(t)));
        append(t)
    }
}

/// A proxy or interim response can precede the final response. Every new
/// status line starts a fresh quota observation, even if its code is missing.
fn response_line<'a>(prior: (Option<&'a str>, bool), status: Option<Option<&'a str>>,
    exhausted: bool) -> (out: (Option<&'a str>, bool))
    ensures match status {
        Some(code) => out == (code, false),
        None => out == (prior.0, prior.1 || exhausted),
    },
{
    match status {
        Some(code) => (code, false),
        None => (prior.0, prior.1 || exhausted),
    }
}

fn page_failure(response: (Option<&str>, bool)) -> (message: Option<&'static str>)
    ensures match response.0 {
        None => message is None,
        Some(code) => if code@ == "429"@ || (code@ == "403"@ && response.1) {
            message == Some("GitHub API rate limit reached.")
        } else if code@ == "401"@ || code@ == "403"@ {
            message == Some("GitHub API access denied.")
        } else { message is None },
    },
{
    let Some(code) = response.0 else { return None; };
    if code == "429" || (code == "403" && response.1) {
        Some("GitHub API rate limit reached.")
    } else if code == "401" || code == "403" {
        Some("GitHub API access denied.")
    } else { None }
}

pub fn page_source(cached:bool, observed:bool) -> (out:PageSource)
    ensures out == if cached {PageSource::Cached} else if observed {PageSource::Host} else {PageSource::Resolver},
{ if cached {PageSource::Cached} else if observed {PageSource::Host} else {PageSource::Resolver} }

pub enum PageResult { Continue(u64), Complete, Invalid, Overflow }
pub fn advance_page(page:u64, state:&str) -> (out:PageResult)
    ensures out == if state@ == "done"@ { PageResult::Complete }
        else if state@ != "next"@ { PageResult::Invalid }
        else if page == u64::MAX { PageResult::Overflow }
        else { PageResult::Continue((page+1) as u64) },
{
    match page_state(state) {
        PageState::Done => PageResult::Complete,
        PageState::Invalid => PageResult::Invalid,
        PageState::Next if page == u64::MAX => PageResult::Overflow,
        PageState::Next => PageResult::Continue(page+1),
    }
}

/// A page may be interpreted only with the header file produced by its fetch.
pub trait ReleasePages<H,E> {
    spec fn fetches(&self) -> Seq<(u64,Result<H,E>)>;
    spec fn states(&self) -> Seq<(H,Result<String,E>)>;
    fn fetch(&mut self, page:u64) -> (out:Result<H,E>)
        requires page > 0, old(self).fetches().len() == old(self).states().len(),
        ensures final(self).fetches() == old(self).fetches().push((page,out)),
            final(self).states() == old(self).states();
    fn resolve(&mut self, header:H) -> (out:Result<String,E>)
        requires old(self).fetches().len() == old(self).states().len()+1,
            old(self).fetches().last().1 == Ok::<H,E>(header),
        ensures final(self).states() == old(self).states().push((header,out)),
            final(self).fetches() == old(self).fetches();
}

#[derive(Debug, PartialEq, Eq)]
pub enum PageError<E> { Command(E), Invalid(String), Overflow }

pub open spec fn resolved<H,E>(fetch:(u64,Result<H,E>), state:(H,Result<String,E>), page:int) -> bool {
    fetch.0 == page && fetch.1 == Ok::<H,E>(state.0)
}

pub open spec fn next_header<H,E>(fetch:(u64,Result<H,E>), state:(H,Result<String,E>), page:int) -> bool {
    resolved(fetch,state,page) && (state.1 matches Ok(s) && s@ == "next"@)
}

/// A failed download has no resolver call. Every earlier page was fetched
/// exactly once, in order, and the resolver explicitly requested another.
pub fn read_pages<H,E,P:ReleasePages<H,E>>(io:&mut P) -> (out:Result<(),PageError<E>>)
    requires old(io).fetches().len() == old(io).states().len(),
    ensures ({
        let f = old(io).fetches().len() as int;
        let r = old(io).states().len() as int;
        let downloads = final(io).fetches();
        let states = final(io).states();
        let page = downloads.len() - f;
        &&& downloads.take(f) == old(io).fetches()
        &&& states.take(r) == old(io).states()
        &&& 1 <= page <= u64::MAX
        &&& forall|i:int| 0 <= i < page-1 ==>
            next_header(#[trigger] downloads[f+i],states[r+i],i+1)
        &&& match downloads.last().1 {
            Err(e) => states.len() == r+page-1 && downloads.last().0 == page
                && out == Err::<(),PageError<E>>(PageError::Command(e)),
            Ok(_) => states.len() == r+page && resolved(downloads.last(),states.last(),page)
                && match states.last().1 {
                    Err(e) => out == Err::<(),PageError<E>>(PageError::Command(e)),
                    Ok(s) => if s@ == "done"@ { out == Ok::<(),PageError<E>>(()) }
                        else if s@ == "next"@ { page == u64::MAX && out == Err::<(),PageError<E>>(PageError::Overflow) }
                        else { out == Err::<(),PageError<E>>(PageError::Invalid(s)) },
                },
        }
    }),
{
    let ghost f = io.fetches().len() as int;
    let ghost r = io.states().len() as int;
    let mut page = 1u64;
    loop
        invariant 1 <= page, f == r, f == old(io).fetches().len(), r == old(io).states().len(),
            io.fetches().len() == f+page-1, io.states().len() == r+page-1,
            io.fetches().take(f) == old(io).fetches(), io.states().take(r) == old(io).states(),
            forall|i:int| 0 <= i < page-1 ==>
                next_header(#[trigger] io.fetches()[f+i],io.states()[r+i],i+1),
        decreases u64::MAX-page,
    {
        let ghost prior = io.fetches();
        let ghost seen = io.states();
        let fetch = io.fetch(page);
        assert(io.fetches().take(f) =~= prior.take(f));
        assert(forall|i:int| 0 <= i < page-1 ==>
            next_header(#[trigger] io.fetches()[f+i],io.states()[r+i],i+1));
        let header = match fetch {
            Ok(h) => h,
            Err(e) => return Err(PageError::Command(e)),
        };
        let result = io.resolve(header);
        assert(io.states().take(r) =~= seen.take(r));
        assert(forall|i:int| 0 <= i < page-1 ==>
            next_header(#[trigger] io.fetches()[f+i],io.states()[r+i],i+1));
        let state = match result {
            Ok(s) => s,
            Err(e) => return Err(PageError::Command(e)),
        };
        match advance_page(page,state.as_str()) {
            PageResult::Continue(next) => {
                assert(next_header(io.fetches().last(),io.states().last(),page as int));
                page = next;
            },
            PageResult::Complete => return Ok(()),
            PageResult::Invalid => return Err(PageError::Invalid(state)),
            PageResult::Overflow => return Err(PageError::Overflow),
        }
    }
}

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

fn action_setting<E>(key: &str, observed: Result<String,E>) -> (out: Result<String,Failure>)
    ensures match observed {
        Ok(value) => out == Ok::<String,Failure>(value),
        Err(_) => out matches Err(e) && e.status == 1
            && (e.message matches Some(text) && text@ == "missing "@ + key@),
    },
{
    match observed {
        Ok(value) => Ok(value),
        Err(_) => {
            let mut text = "missing ".to_string();
            text.push_str(key);
            Err(diagnostic(text))
        }
    }
}

fn registry_failure(message: String) -> (out: Failure)
    ensures out.status == 5, out.message == Some(message),
{
    Failure { status: 5, message: Some(message) }
}

enum EntryError { Index, Program }

/// A null entry can be indexed, but has no string program. Preserve the
/// original string and the byte offset of its name for the UTF-8 adapter.
fn registered_entry(object: bool, null: bool, program: Option<&str>)
    -> (out: Result<Option<(&str, usize)>, EntryError>)
    ensures if !object && !null {
        out is Err && out->Err_0 is Index
    } else if !object || program is None {
        out is Err && out->Err_0 is Program
    } else {
        let path = program.unwrap();
        let prefix = ".chrono-harness/bin/".spec_bytes();
        if prefix.is_prefix_of(path.spec_bytes()) {
            out == Ok::<Option<(&str,usize)>,EntryError>(Some((path, prefix.len() as usize)))
        } else { out == Ok::<Option<(&str,usize)>,EntryError>(None) }
    },
{
    if !object && !null { return Err(EntryError::Index); }
    if !object { return Err(EntryError::Program); }
    let Some(path) = program else { return Err(EntryError::Program); };
    if let Some(offset) = program_offset(path) {
        Ok(Some((path, offset)))
    } else { Ok(None) }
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

pub open spec fn channel_byte(b:u8) -> bool {
    48 <= b <= 57 || 65 <= b <= 90 || 97 <= b <= 122 || b == 45 || b == 46
}

pub fn channel_text(bytes:&[u8]) -> (ok:bool)
    ensures ok == (bytes.len() > 0 && forall|i:int| 0 <= i < bytes.len() ==> channel_byte(#[trigger] bytes[i])),
{
    let mut i=0;
    while i < bytes.len()
        invariant i <= bytes.len(), forall|j:int| 0 <= j < i ==> channel_byte(#[trigger] bytes[j]),
        decreases bytes.len() - i,
    {
        let b=bytes[i];
        if !((48 <= b && b <= 57) || (65 <= b && b <= 90) || (97 <= b && b <= 122)
            || b == 45 || b == 46) { return false; }
        i += 1;
    }
    !bytes.is_empty()
}

pub enum Channel { Named, Invalid, Exact(bool), Grep }

pub fn channel(value: &str, observe: bool) -> (out: Channel)
    ensures ({
        let bytes = value.spec_bytes();
        if value@ == "stable"@ || value@ == "preview"@ { out is Named }
        else if !(bytes.len() > 0 && forall|i:int| 0 <= i < bytes.len() ==> channel_byte(#[trigger] bytes[i])) {
            out is Invalid
        } else if observe { out is Grep }
        else { out == Channel::Exact(tag_prefix(bytes) == Some((2u8,true)) || tag_prefix(bytes) == Some((3u8,true))) }
    }),
{
    if value == "stable" || value == "preview" { Channel::Named }
    else if !channel_text(value.as_bytes()) { Channel::Invalid }
    else if observe { Channel::Grep }
    else { Channel::Exact(exact_tag(value.as_bytes())) }
}

pub fn scratch_owned(same_parent: bool, prefix: bool, real_directory: bool) -> (ok: bool)
    ensures ok == (same_parent && prefix && real_directory),
{ same_parent && prefix && real_directory }

pub fn digest_matches(actual:&str, expected:&str) -> (ok:bool)
    ensures ok == (actual@ == expected@),
{ actual == expected }

/// Command substitution drops all trailing line feeds. Unix paths otherwise
/// keep their original bytes, including carriage returns and embedded LF.
fn shell_bytes(input: Vec<u8>) -> (out: Vec<u8>)
    ensures
        out.len() <= input.len(),
        out@ == input@.take(out.len() as int),
        out.len() > 0 ==> out@.last() != 10,
        forall|i:int| out.len() <= i < input.len() ==> #[trigger] input[i] == 10,
{
    let mut bytes = input;
    while bytes.len() > 0 && bytes[bytes.len() - 1] == 10
        invariant
            bytes.len() <= input@.len(),
            bytes@ == input@.take(bytes.len() as int),
            forall|i:int| bytes.len() <= i < input@.len() ==> #[trigger] input@[i] == 10,
        decreases bytes.len(),
    {
        let ghost last = bytes@.len() - 1;
        assert(input@[last] == 10);
        bytes.pop();
        assert(bytes@ =~= input@.take(last));
    }
    bytes
}

/// The shell recipe uses the first literal space, not general whitespace.
fn digest_field(bytes: &[u8]) -> (out: &[u8])
    ensures
        out.len() <= bytes.len(),
        out@ == bytes@.take(out.len() as int),
        out.len() < bytes.len() ==> bytes[out.len() as int] == 32,
        forall|i:int| 0 <= i < out.len() ==> #[trigger] out[i] != 32,
{
    let mut end = 0;
    while end < bytes.len() && bytes[end] != b' '
        invariant end <= bytes.len(), forall|i:int| 0 <= i < end ==> #[trigger] bytes[i] != 32,
        decreases bytes.len() - end,
    {
        end += 1;
    }
    bytes.split_at(end).0
}

fn command_file(regular: bool, mode: u32) -> (ok: bool)
    ensures ok == (regular && (mode & 0o111u32) != 0),
{
    regular && mode & 0o111 != 0
}

/// Preserve the inherited byte lists, including any separators inside them.
/// The legacy overlay is always ignored. A live overlay still reads selected.
fn mise_paths(mut ignored:Vec<u8>, mut trusted:Vec<u8>, mut legacy:Vec<u8>,
    mut selected:Vec<u8>, mut work:Vec<u8>, overlay:bool) -> (paths:(Vec<u8>,Vec<u8>))
    ensures
        paths.0@ == (if ignored@.len() == 0 { seq![] } else { ignored@.push(b':') })
            + legacy@ + (if overlay { seq![] } else { seq![b':'] + selected@ }),
        paths.1@ == if trusted@.len() == 0 { work@ } else { work@.push(b':') + trusted@ },
{
    if !ignored.is_empty() { ignored.push(b':'); }
    ignored.append(&mut legacy);
    if !overlay {
        ignored.push(b':');
        ignored.append(&mut selected);
    }
    if !trusted.is_empty() {
        work.push(b':');
        work.append(&mut trusted);
    }
    (ignored,work)
}

/// A direct installer mise call always uses its own paths. Other children
/// inherit the caller's environment until the host exports the version recipe.
fn child_paths<'a,T>(direct:bool, exported:bool, ignored:&'a T, trusted:&'a T)
    -> (paths:Option<[(&'static str,&'a T);2]>)
    ensures if direct || exported {
        paths matches Some(p) && p[0].0@ == "MISE_IGNORED_CONFIG_PATHS"@ && p[0].1 == ignored
            && p[1].0@ == "MISE_TRUSTED_CONFIG_PATHS"@ && p[1].1 == trusted
    } else { paths.is_none() },
{
    if direct || exported {
        Some([("MISE_IGNORED_CONFIG_PATHS",ignored), ("MISE_TRUSTED_CONFIG_PATHS",trusted)])
    } else { None }
}

/// Route a declared command through its original invocation, preserving the result.
pub fn command_path<T,U,A,B>(declared:bool, input:U, host:A, direct:B) -> (out:T)
    where A: FnOnce(U) -> T, B: FnOnce(U) -> T,
    requires if declared { host.requires((input,)) } else { direct.requires((input,)) },
    ensures if declared { host.ensures((input,),out) } else { direct.ensures((input,),out) },
{
    if declared { host(input) } else { direct(input) }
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

/// A packaged request must check startup files before even an empty plan
/// can run the host's plain installation.
pub fn startup<T,E,F:FnOnce(T)->Result<(),E>>(foreign:Option<T>, count:usize, sources:F)
    -> (plain:Result<bool,E>)
    requires foreign matches Some(t) ==> sources.requires((t,)),
    ensures match foreign {
        None => plain == Ok::<bool,E>(count == 0),
        Some(t) => match plain {
            Err(e) => sources.ensures((t,),Err(e)),
            Ok(v) => v == (count == 0) && sources.ensures((t,),Ok(())),
        },
    },
{
    if let Some(t) = foreign { sources(t)?; }
    Ok(count == 0)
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

pub open spec fn valid_registration(repo:Seq<u8>, program:Seq<u8>, variable:Seq<u8>,
    prefix:bool, suffix:bool, fresh:bool) -> bool
{
    spec_component_name(repo) && spec_component_name(program) && prefix && suffix && fresh
        && forall|i:int| 0 <= i < variable.len() ==> (65 <= #[trigger] variable[i] <= 90
            || 48 <= variable[i] <= 57 || variable[i] == 95)
}

pub fn registration_bytes(repo:&[u8], program:&[u8], variable:&[u8], prefix:bool, suffix:bool, fresh:bool)
    -> (valid:bool)
    ensures valid == valid_registration(repo@,program@,variable@,prefix,suffix,fresh),
{
    component_name(repo) && component_name(program) && prefix && suffix
        && component_environment_bytes(variable) && fresh
}

enum RegistrationError { Source, Fields, Repository }

/// A missing organization prefix takes precedence over field errors, and a
/// repeated environment name takes precedence over a repeated repository.
fn registration(repository:Option<&[u8]>, program:&[u8], variable:&[u8],
    prefix:bool, suffix:bool, fresh_variable:bool, fresh_repository:bool)
    -> (out:Result<(),RegistrationError>)
    ensures out == match repository {
        None => Err(RegistrationError::Source),
        Some(repo) => if !valid_registration(repo@,program@,variable@,prefix,suffix,fresh_variable) {
            Err(RegistrationError::Fields)
        } else if !fresh_repository { Err(RegistrationError::Repository) }
        else { Ok(()) },
    },
{
    let Some(repo) = repository else { return Err(RegistrationError::Source); };
    if !registration_bytes(repo,program,variable,prefix,suffix,fresh_variable) {
        return Err(RegistrationError::Fields);
    }
    if !fresh_repository { return Err(RegistrationError::Repository); }
    Ok(())
}

pub fn composite_layout(using:&str, shell:&str, components:usize, bindings:usize) -> (ok:bool)
    ensures ok == (using@ == "composite"@ && shell@ == "bash"@ && components > 0 && components == bindings),
{ using == "composite" && shell == "bash" && components > 0 && components == bindings }

pub fn selected_component(id:&[u8], oid:&[u8], new_id:bool, new_var:bool) -> (ok:bool)
    ensures ok == (new_id && new_var && spec_component_name(id@) && oid.len() == 40
        && forall|i:int| 0 <= i < oid.len() ==> component_hex_digit(#[trigger] oid[i])),
{ new_id && new_var && fixed_component_identity(id,oid) }

fn lock_workflow<'a,T>(version:Option<&str>, uses:Option<&'a [T]>)
    -> (out:Result<&'a [T],&'static str>)
    ensures out == if !(version matches Some(v) && v@ == "v0.0.3"@) {
        Err("unsupported GitHub Actions lock version")
    } else { match uses {
        Some(entries) => Ok(entries),
        None => Err("missing workflow in GitHub Actions lock"),
    }},
{
    match version {
        Some(v) if v == "v0.0.3" => match uses {
            Some(entries) => Ok(entries),
            None => Err("missing workflow in GitHub Actions lock"),
        },
        _ => Err("unsupported GitHub Actions lock version"),
    }
}

spec fn references(reads:Seq<Option<&str>>, key:&str) -> nat
    decreases reads.len(),
{
    if reads.len() == 0 { 0 }
    else { references(reads.drop_last(),key)
        + if reads.last() matches Some(s) && s@ == key@ { 1nat } else { 0nat } }
}

/// Count every occurrence, including nonadjacent duplicates. YAML decoding
/// supplies the string view of each entry. Nonstrings never match.
fn lock_references<'a,T,F>(uses:&'a [T], key:&str, read:F) -> (count:usize)
    where F:Fn(&'a T)->Option<&'a str>,
    requires forall|i:int| 0 <= i < uses.len() ==> read.requires((&uses[i],)),
    ensures exists|seen:Seq<Option<&str>>| #![trigger seen.len()]
        seen.len() == uses.len() && count == references(seen,key)
        && forall|i:int| 0 <= i < uses.len() ==> read.ensures((&uses[i],),#[trigger] seen[i]),
{
    let mut i = 0usize;
    let mut count = 0usize;
    let ghost mut seen:Seq<Option<&str>> = Seq::empty();
    while i < uses.len()
        invariant
            count <= i <= uses.len(),
            forall|j:int| 0 <= j < uses.len() ==> read.requires((&uses[j],)),
            seen.len() == i, count == references(seen,key),
            forall|j:int| 0 <= j < i ==> read.ensures((&uses[j],),#[trigger] seen[j]),
        decreases uses.len()-i,
    {
        let value = read(&uses[i]);
        proof {
            let next = seen.push(value);
            assert(next.drop_last() =~= seen);
            assert(next.last() == value);
            seen = next;
        }
        if let Some(text) = value {
            if text == key { count += 1; }
        }
        i += 1;
    }
    count
}

fn lock_host(host:Option<Option<&str>>) -> (ok:bool)
    ensures ok == (host is None || (host matches Some(Some(name)) && name@ == "github.com"@)),
{
    match host { None => true, Some(Some(name)) => name == "github.com", Some(None) => false }
}

fn pin_result(valid:bool, repository:&str) -> (out:Result<(),Failure>)
    ensures if valid { out == Ok::<(),Failure>(()) }
        else { out matches Err(e) && e.status == 1 && (e.message matches Some(text)
            && text@ == "component pin disagrees with the GitHub Actions lock: "@ + repository@) },
{
    if valid { return Ok(()); }
    let mut message = "component pin disagrees with the GitHub Actions lock: ".to_string();
    message.push_str(repository);
    Err(diagnostic(message))
}

pub fn component_pin(references:usize, actual:(Option<u64>,Option<u64>),
    expected:(Option<u64>,Option<u64>), host_ok:bool, revision:Option<&str>, oid:&str) -> (valid:bool)
    ensures valid == (references == 1 && host_ok && (revision matches Some(r) && r@ == oid@)
        && actual == expected && (actual.0 matches Some(owner) && owner > 0)
        && (actual.1 matches Some(repo) && repo > 0)),
{
    let identity = match (actual,expected) {
        ((Some(a),Some(b)),(Some(c),Some(d))) => locked_component_repository(a,b,c,d),
        _ => false,
    };
    references == 1 && identity && host_ok && match revision {Some(r) => r == oid, None => false}
}

pub fn declared_site(step:&str) -> (source:bool)
    ensures source == (step@ == "verified_path"@ || step@ == "binding_which"@ || step@ == "publish"@
        || step@ == "remove_empty"@ || step@ == "fixed_table"@),
{
    step == "verified_path" || step == "binding_which" || step == "publish"
        || step == "remove_empty" || step == "fixed_table"
}

pub fn which_site(staged:bool) -> (site:&'static str)
    ensures site@ == if staged { "installed_which"@ } else { "binding_which"@ },
{ if staged { "installed_which" } else { "binding_which" } }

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

/// Check the live inputs even when there are no selected versions to stamp.
fn stamp_receipt(empty: bool, pins: &str, request: &str, live_pins: &str, live_request: &str)
    -> (out: Result<bool, &'static str>)
    ensures if pins@ == live_pins@ && request@ == live_request@ {
        out == Ok::<bool, &'static str>(!empty)
    } else { out matches Err(e) && e@ == "Installation inputs changed before publication."@ },
{
    if !receipt_inputs_match(pins, request, live_pins, live_request) {
        Err("Installation inputs changed before publication.")
    } else { Ok(!empty) }
}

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

/// Every delimiter (including the final end of input) must close one
/// nonempty component other than "." or "..".
pub open spec fn config_part(path:Seq<u8>, start:int, end:int) -> bool {
    0 <= start < end && (start == 0 || path[start-1] == 47)
        && (forall|j:int| start <= j < end ==> #[trigger] path[j] != 47)
        && !(end-start == 1 && path[start] == 46)
        && !(end-start == 2 && path[start] == 46 && path[start+1] == 46)
}

pub open spec fn config_component(path:Seq<u8>, end:int) -> bool {
    exists|start:int| config_part(path,start,end)
}

pub open spec fn config_prefix(path:Seq<u8>, end:int) -> bool {
    0 <= end <= path.len() && (end == path.len() || path[end] == 47)
}

pub fn registry_path(path:&[u8]) -> (ok:bool)
    ensures ok == (forall|end:int| #[trigger] config_prefix(path@,end)
        ==> config_component(path@,end)),
{
    let mut start = 0usize;
    let mut end = 0usize;
    loop
        invariant start <= end <= path.len(), start == 0 || path[start-1] == 47,
            forall|j:int| start <= j < end ==> #[trigger] path[j] != 47,
            forall|j:int| 0 <= j < end && #[trigger] config_prefix(path@,j)
                ==> config_component(path@,j),
        decreases path.len()-end,
    {
        if end == path.len() || path[end] == b'/' {
            assert(config_prefix(path@,end as int));
            let bytes = path.split_at(end).0.split_at(start).1;
            if !registry_segment(bytes) {
                proof {
                    if config_component(path@,end as int) {
                        let k = choose|k:int| config_part(path@, k, end as int);
                        if k < start { assert(path[start-1] != 47); }
                        if k > start { assert(path[k-1] != 47); }
                        assert(k == start);
                        assert(false);
                    }
                }
                return false;
            }
            assert(config_part(path@,start as int,end as int));
            assert(config_component(path@,end as int));
            if end == path.len() { return true; }
            start = end+1;
        }
        end += 1;
    }
}

pub enum ConfigError { Invalid, Link(usize), Missing }

/// Prefixes are visited from the leaf back to the root. Only after every
/// link check succeeds may the file observation decide admission.
pub fn inspect_config<L:Fn(usize)->bool, R:FnOnce()->bool>(path:&[u8], linked:L, regular:R)
    -> (result:Result<(),ConfigError>)
    requires forall|i:usize| #[trigger] config_prefix(path@,i as int) ==> linked.requires((i,)),
        regular.requires(()),
    ensures (result matches Err(ConfigError::Invalid)) ==
            !(forall|end:int| #[trigger] config_prefix(path@,end) ==> config_component(path@,end)),
        match result {
            Err(ConfigError::Invalid) => true,
            Err(ConfigError::Link(i)) => config_prefix(path@,i as int) && linked.ensures((i,),true)
                && forall|j:usize| i < j && #[trigger] config_prefix(path@,j as int) ==> linked.ensures((j,),false),
            _ => regular.ensures((),result is Ok)
                && forall|j:usize| #[trigger] config_prefix(path@,j as int) ==> linked.ensures((j,),false),
        },
{
    if !registry_path(path) { return Err(ConfigError::Invalid); }
    let mut i = path.len();
    loop
        invariant i <= path.len(), regular.requires(()),
            forall|end:int| #[trigger] config_prefix(path@,end) ==> config_component(path@,end),
            forall|j:usize| #[trigger] config_prefix(path@,j as int) ==> linked.requires((j,)),
            forall|j:usize| i < j && #[trigger] config_prefix(path@,j as int) ==> linked.ensures((j,),false),
        decreases i,
    {
        if i == path.len() || path[i] == b'/' {
            assert(config_prefix(path@,i as int));
            let found = linked(i);
            assert(linked.ensures((i,),found));
            if found { return Err(ConfigError::Link(i)); }
        }
        if i == 0 {
            assert(!config_prefix(path@, 0));
            assert(forall|j:usize| #[trigger] config_prefix(path@,j as int) ==> linked.ensures((j,),false));
            let file = regular();
            assert(regular.ensures((),file));
            return if file { Ok(()) } else { Err(ConfigError::Missing) };
        }
        i -= 1;
    }
}

/// Native code supplies the platform constants, action structures and syscall results.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TrapEvent<A,E> {
    Read(i32, Result<(A,usize),E>),
    Set(i32, Result<(),E>),
    Restore(i32,A),
}

pub trait TrapSystem<A,E> {
    spec fn events(&self) -> Seq<TrapEvent<A,E>>;
    fn read_action(&mut self, signal:i32) -> (out:Result<(A,usize),E>)
        ensures final(self).events() == old(self).events().push(TrapEvent::Read(signal,out));
    fn set_handler(&mut self, signal:i32) -> (out:Result<(),E>)
        ensures final(self).events() == old(self).events().push(TrapEvent::Set(signal,out));
    fn restore_action(&mut self, signal:i32, previous:A) -> (ok:bool)
        ensures final(self).events() == old(self).events().push(TrapEvent::Restore(signal,previous));
}

/// One successful step either leaves an inherited ignore alone, or records the
/// exact action read for the signal whose new handler was accepted.
pub open spec fn trap_prefix<A,E>(signals:Seq<i32>, ignored:usize,
    start:Seq<TrapEvent<A,E>>, end:Seq<TrapEvent<A,E>>, saved:Seq<(i32,A)>) -> bool
    decreases signals.len(),
{
    if signals.len() == 0 {
        end == start && saved.len() == 0
    } else {
        let s = signals.last();
        exists|prior:Seq<TrapEvent<A,E>>, stack:Seq<(i32,A)>, previous:Option<A>|
            #![trigger trap_success(s,ignored,prior,end,previous), after_trap(stack,s,previous)]
            trap_prefix(signals.drop_last(),ignored,start,prior,stack)
            && trap_success(s,ignored,prior,end,previous)
            && saved == after_trap(stack,s,previous)
    }
}

pub open spec fn after_trap<A>(stack:Seq<(i32,A)>, s:i32, previous:Option<A>) -> Seq<(i32,A)> {
    match previous { Some(a) => stack.push((s,a)), None => stack }
}

pub open spec fn trap_success<A,E>(s:i32, ignored:usize, prior:Seq<TrapEvent<A,E>>,
    end:Seq<TrapEvent<A,E>>, previous:Option<A>) -> bool {
    match previous {
        None => exists|a:A| end == prior.push(TrapEvent::Read(s,Ok((a,ignored)))),
        Some(a) => exists|h:usize| h != ignored && end ==
            prior.push(TrapEvent::Read(s,Ok((a,h)))).push(TrapEvent::Set(s,Ok(()))),
    }
}

pub open spec fn trap_failure<A,E>(s:i32, ignored:usize, prior:Seq<TrapEvent<A,E>>,
    end:Seq<TrapEvent<A,E>>, error:E) -> bool {
    end == prior.push(TrapEvent::Read(s,Err(error))) ||
        exists|action:A, handler:usize| handler != ignored
            && end == prior.push(TrapEvent::Read(s,Ok((action,handler)))).push(TrapEvent::Set(s,Err(error)))
}

pub open spec fn unwound<A,E>(events:Seq<TrapEvent<A,E>>, saved:Seq<(i32,A)>) -> Seq<TrapEvent<A,E>>
    decreases saved.len(),
{
    if saved.len() == 0 { events }
    else { unwound(events.push(TrapEvent::Restore(saved.last().0,saved.last().1)),saved.drop_last()) }
}

/// Attempt every restoration even if the OS rejects one. Never replace the first error.
pub fn restore_traps<A,E,S:TrapSystem<A,E>>(io:&mut S, saved:&mut Vec<(i32,A)>)
    ensures final(saved).len() == 0,
        final(io).events() == unwound(old(io).events(),old(saved)@),
{
    while !saved.is_empty()
        invariant unwound(io.events(),saved@) == unwound(old(io).events(),old(saved)@),
        decreases saved.len(),
    {
        let ghost stack = saved@;
        let (signal,previous) = saved.pop().unwrap();
        let _ = io.restore_action(signal,previous);
        assert(saved@ =~= stack.drop_last());
    }
}

fn install_trap<A,E,S:TrapSystem<A,E>>(io:&mut S, signal:i32, ignored:usize)
    -> (out:Result<Option<A>,E>)
    ensures match out {
        Err(e) => trap_failure(signal,ignored,old(io).events(),final(io).events(),e),
        Ok(a) => trap_success(signal,ignored,old(io).events(),final(io).events(),a),
    },
{
    let (previous,handler) = io.read_action(signal)?;
    let ghost read = old(io).events().push(TrapEvent::Read(signal,Ok((previous,handler))));
    assert(io.events() == read);
    if handler == ignored { return Ok(None); }
    io.set_handler(signal)?;
    Ok(Some(previous))
}

proof fn extend_traps<A,E>(signals:Seq<i32>, ignored:usize, start:Seq<TrapEvent<A,E>>,
    prior:Seq<TrapEvent<A,E>>, stack:Seq<(i32,A)>, end:Seq<TrapEvent<A,E>>, previous:Option<A>)
    requires signals.len() > 0, trap_prefix(signals.drop_last(),ignored,start,prior,stack),
        trap_success(signals.last(),ignored,prior,end,previous),
    ensures trap_prefix(signals,ignored,start,end,after_trap(stack,signals.last(),previous)),
{}

/// Install in the supplied HUP, INT, TERM order. On the first failure roll back
/// the successful prefix before the caller sees the original error.
pub fn install_traps<A,E,S:TrapSystem<A,E>>(io:&mut S, signals:[i32;3], ignored:usize)
    -> (out:Result<Vec<(i32,A)>,E>)
    ensures match out {
        Ok(saved) => trap_prefix(signals@,ignored,old(io).events(),final(io).events(),saved@),
        Err(e) => exists|i:int, prior:Seq<TrapEvent<A,E>>, stack:Seq<(i32,A)>, stop:Seq<TrapEvent<A,E>>|
            #![trigger trap_prefix(signals@.take(i),ignored,old(io).events(),prior,stack), unwound(stop,stack)]
            0 <= i < 3 && trap_prefix(signals@.take(i),ignored,old(io).events(),prior,stack)
            && trap_failure(signals[i],ignored,prior,stop,e) && final(io).events() == unwound(stop,stack),
    },
{
    let mut saved = Vec::new();
    let mut i = 0;
    while i < 3
        invariant i <= 3, trap_prefix(signals@.take(i as int),ignored,old(io).events(),io.events(),saved@),
        decreases 3-i,
    {
        let ghost prior = io.events();
        let ghost stack = saved@;
        let signal = signals[i];
        match install_trap(io,signal,ignored) {
            Err(e) => {
                let ghost stop = io.events();
                restore_traps(io,&mut saved);
                assert(io.events() == unwound(stop,stack));
                return Err(e);
            }
            Ok(previous) => {
                proof {
                    assert(signals@.take(i+1).drop_last() =~= signals@.take(i as int));
                    assert(signals@.take(i+1).last() == signal);
                    extend_traps(signals@.take(i+1),ignored,old(io).events(),prior,stack,io.events(),previous);
                }
                if let Some(action) = previous { saved.push((signal,action)); }
            }
        }
        i += 1;
    }
    assert(signals@.take(3) =~= signals@);
    Ok(saved)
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

struct Lookup {
    status: u8,
    search_path: bool,
    reason: &'static str,
}

/// Preserve other IO errors. Only macOS reports the path of a denied program.
fn lookup_error(missing: bool, denied: bool, macos: bool) -> (out: Option<Lookup>)
    ensures match out {
        None => !missing && !denied,
        Some(info) => {
            &&& missing || denied
            &&& info.status == if missing || !macos { 127u8 } else { 1u8 }
            &&& info.search_path == (macos && denied)
            &&& info.reason@ == if !missing { "Permission denied"@ }
                else if macos { "command not found"@ } else { "not found"@ }
        },
    },
{
    if !missing && !denied { return None; }
    let reason = match (missing, macos) {
        (true, true) => "command not found",
        (true, false) => "not found",
        (false, _) => "Permission denied",
    };
    Some(Lookup {
        status: shell_lookup_status(missing, denied, macos),
        search_path: macos && denied,
        reason,
    })
}

/// A sourced definition can replace an existing location, never create one.
fn shell_location<T>(macos: bool, entry: Option<T>, definition: Option<T>, line: Option<u64>)
    -> (out: Option<(T,u64)>)
    ensures out == match (entry, line) {
        (Some(path), Some(n)) => Some((
            if macos && definition is Some { definition.unwrap() } else { path }, n)),
        _ => None,
    },
{
    let (Some(path), Some(n)) = (entry, line) else { return None; };
    if macos {
        if let Some(source) = definition { return Some((source,n)); }
    }
    Some((path,n))
}

/// Return the live guard alongside the outcome so it remains in scope
/// during cleanup. A failed setup must not bypass the cleanup caller.
pub fn guarded_install<G,E,A,B>(host:bool, setup:A, run:B)
    -> (out:(Option<G>,Result<(),E>))
    where A:FnOnce()->Result<G,E>, B:FnOnce()->Result<(),E>,
    requires host ==> setup.requires(()), run.requires(()),
    ensures match out.0 {
        Some(g) => host && setup.ensures((),Ok(g)) && run.ensures((),out.1),
        None => if host { out.1 matches Err(e) && setup.ensures((),Err(e)) }
                else { run.ensures((),out.1) },
    },
{
    let guard = if host {
        match setup() {
            Ok(g) => Some(g),
            Err(error) => return (None,Err(error)),
        }
    } else { None };
    (guard,run())
}

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub enum Scratch { Work, Downloads }

/// The exit handler stops at the first failed removal. Otherwise the
/// reported outcome, including a failed trap installation, is unchanged.
pub fn finish_install<P,R:FnOnce(String),F:Fn(Scratch,P)->Result<(),Failure>>(
    host:bool, result:Result<(),Failure>, emit:R, work:P, downloads:Option<P>, remove:F,
) -> (out:Result<(),Failure>)
    requires result matches Err(e) ==> (e.message matches Some(text) ==> emit.requires((text,))),
        remove.requires((Scratch::Work,work)),
        downloads matches Some(d) ==> remove.requires((Scratch::Downloads,d)),
    ensures if !host { out == result } else {
        let reported = match result {
            Ok(()) => Ok::<(),Failure>(()),
            Err(e) => Err::<(),Failure>(Failure{status:e.status,message:None}),
        };
        &&& result matches Err(e) ==> (e.message matches Some(text) ==> emit.ensures((text,),()))
        &&& (out is Err && remove.ensures((Scratch::Work,work),out))
        || (remove.ensures((Scratch::Work,work),Ok(())) && match downloads {
            None => out == reported,
            Some(d) => (out is Err && remove.ensures((Scratch::Downloads,d),out))
                || (remove.ensures((Scratch::Downloads,d),Ok(())) && out == reported),
        })
    },
{
    if !host { return result; }
    let result = report_once(result,emit);
    remove(Scratch::Work,work)?;
    if let Some(d) = downloads { remove(Scratch::Downloads,d)?; }
    result
}

/// The outer installer must see the original exit without a second copy of the message.
fn report_once<T,F:FnOnce(String)>(result: Result<T,Failure>, emit: F)
    -> (out: Result<T,Failure>)
    requires result matches Err(e) ==> (e.message matches Some(text) ==> emit.requires((text,))),
    ensures match result {
        Ok(value) => out == Ok::<T,Failure>(value),
        Err(e) => {
            &&& out matches Err(rest) && rest.status == e.status && rest.message is None
            &&& e.message matches Some(text) ==> emit.ensures((text,),())
        },
    },
{
    match result {
        Ok(value) => Ok(value),
        Err(e) => {
            if let Some(text) = e.message { emit(text); }
            Err(Failure { status: e.status, message: None })
        },
    }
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
        EntryError, Failure, Recipe, Selected, Step, admitted_target, recipe, registry_failure,
        require_registered, steps,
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
        // verus-boundary 7496c6bed7b2c75d19320950bd4e0e21a41cfa8aed6a7e5a5f99d4c3214c850a Open the declared startup member and format its OS-dependent diagnostic with the code from source_open_status.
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

    // verus-boundary 97983f7a6804a9cc2cf5a5cbce88fdff8659e1b5f9cc68d50e14566142f6a8cb Supply the declared shell site and grep process result to channel. Native exact versions use exact_tag.
    fn validate_channel(value: &str, root: &Path, plan: &Plan) -> Result<()> {
        let accepted = match super::channel(value, plan.observes_command("channel")) {
            super::Channel::Named => return Ok(()),
            super::Channel::Invalid => return fail("Invalid CHRONO_TOOL_CHANNEL."),
            super::Channel::Exact(valid) => valid,
            super::Channel::Grep => {
                use std::io::Seek;
                let mut input = tempfile::tempfile()?;
                writeln!(input, "{value}")?;
                input.rewind()?;
                let mut grep = Command::new("grep");
                grep.args([
                    "-Eq",
                    "^v[0-9]+[.][0-9]+[.][0-9]+(-[A-Za-z0-9-]+([.][A-Za-z0-9-]+)*)?$",
                ]);
                report_error(shell_input(
                    root,
                    &mut grep,
                    plan.command_lines.get("channel").copied(),
                    plan.channel_definition.as_deref(),
                    false,
                    input.into(),
                ))
                .is_ok_and(|out| out.status.success())
            }
        };
        asset_identity::require(accepted, || {
            Failure::from(
                "CHRONO_TOOL_CHANNEL expects stable, preview or an exact v tag.".to_owned(),
            )
        })
    }

    // verus-boundary 8fee14d7b5825077efa84f1282e106b24bae3baaeb5279fb9c23a198bac6d166 Extract TOML fields for local_source and same_release_asset, including both platform rows.
    fn local_recipe(settings: &toml::Value, key: &str, tool: &Tool) -> bool {
        let Some(entry) = settings.get("tools").and_then(|t| t.get(key)) else {
            return false;
        };
        let field = |name: &str| entry.get(name).and_then(toml::Value::as_str);
        let properties = field("version")
            .zip(field("bin"))
            .zip(tool.selector.strip_prefix('v'))
            .map(|((version, bin), selected)| (version, bin, selected));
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
        super::local_source(
            properties,
            &tool.command,
            asset("linux-x64", "linux-x86_64"),
            asset("macos-arm64", "macos-aarch64"),
        )
    }

    // verus-boundary b71e4d83feaa4cd714565abb6d15ac4e1057eefe9c1885022f6f256ad58aa73e Pass symlink metadata and the requested file type to admitted_target and format the path error.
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
    // verus-boundary 0b9c2a5a10ef02d7b88d96d6e193a8766342a47c6f5ae1a8fc1a0cb27b1ecf5b Resolve check_targets paths, observe directory entries and supply Unix name comparisons to first_unexpected.
    fn validate_target(root: &Path, mode: Selection) -> Result<()> {
        let legacy = root.join(".config/mise/conf.d/zz-chrono-harness-resolved.toml");
        use super::Target;
        let config = root.join(".chrono-harness");
        let state = config.join("state");
        let selection = state.join("tool-selection");
        let scan = super::check_targets(mode == Selection::MiseOverlay, |target, directory| {
            let path = match target {
                Target::Config => &config,
                Target::State => &state,
                Target::Selection => &selection,
                Target::Legacy => &legacy,
                Target::Versions => &selection.join("versions.toml"),
            };
            validate_path(path, directory)
        })?;
        if !scan {
            return Ok(());
        }
        match fs::read_dir(&selection) {
            Ok(entries) => {
                // POSIX startup visited *, .[!.]* and ..?* in that order.
                use std::os::unix::ffi::OsStrExt;
                let mut first: Option<(u8, OsString)> = None;
                for entry in entries {
                    let name = entry?.file_name();
                    let group = super::selection_group(name == "versions.toml", name.as_bytes());
                    let earlier = first.as_ref().is_some_and(|(_, old)| &name < old);
                    first = super::first_unexpected(first, group, name, earlier);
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

    // verus-boundary ead2266937445f0ce06dfb440afc3dd1ad3f323310666f3fe38101c3ce8907c7 Supply ordered JSON values to checked_map and registered_entry, render the jq diagnostic or copy selected UTF-8 suffixes.
    fn registered_tools(
        tools: Option<RegisteredTools>,
        selected: &str,
        line: usize,
    ) -> Result<Vec<String>> {
        use serde_json::Value;
        let error = |reason: String| {
            registry_failure(format!("jq: error (at {selected}:{line}): {reason}"))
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
        let names = super::checked_map(&entries, |entry| {
            super::registered_entry(
                entry.is_object(),
                entry.is_null(),
                entry["program"].as_str(),
            )
            .map_err(|problem| match problem {
                EntryError::Index => error(format!(
                    "Cannot index {} with string \"program\"",
                    json_kind(entry)
                )),
                EntryError::Program => error("startswith() requires string inputs".into()),
            })
        })?;
        Ok(names
            .into_iter()
            .flatten()
            .map(|(path, offset)| path[offset..].to_owned())
            .collect())
    }

    // verus-boundary fd765538887f9b6eaade5686739a698f70f2d14a48ec064050c25d6a305a698a Read selector JSON for registry and permitted_text, preserving platform lookup diagnostics.
    fn native_registry(root: &Path, registry: &str, platform: &str) -> Result<(String, String)> {
        let source = fs::read_to_string(root.join(registry))?;
        let selector: serde_json::Value =
            serde_json::from_str(&source).map_err(|e| e.to_string())?;
        let schema = selector["schema"].as_str();
        let selected = match super::registry(schema) {
            super::Registry::Platform => selector["platforms"][platform]
                .as_str()
                .filter(|p| super::permitted_text(super::TextKind::Selector, p.as_bytes()))
                .ok_or_else(|| {
                    registry_failure(format!("Missing or invalid host config for {platform}"))
                })?,
            super::Registry::Unsupported => {
                let s = schema.unwrap_or_default();
                return Err(registry_failure(format!(
                    "Unsupported host config selector: {s}"
                )));
            }
            super::Registry::Single => registry,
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

    // verus-boundary 16499d170700fb15742980ec56985fe56c11018894f1a6385f7cfd4a583c076b Observe selected filesystem prefixes for inspect_config and decode jq lines or JSON entries at the byte offset selected by program_offset.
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
        // '/' is ASCII, so each observed end is a UTF-8 boundary.
        super::inspect_config(
            selected.as_bytes(),
            |end| {
                root.join(&selected[..end])
                    .symlink_metadata()
                    .is_ok_and(|m| m.file_type().is_symlink())
            },
            || root.join(&selected).is_file(),
        )
        .map_err(|error| match error {
            super::ConfigError::Invalid => format!("Invalid host config path: {selected}"),
            super::ConfigError::Link(end) => {
                format!("Symbolic link in host config path: {}", &selected[..end])
            }
            super::ConfigError::Missing => format!("Expected a regular host config: {selected}"),
        })?;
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
                .map(|path| path[super::program_offset(path).unwrap_or(0)..].to_owned())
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

    struct PosixSignals;

    impl super::TrapSystem<libc::sigaction, Failure> for PosixSignals {
        // verus-boundary 4b3dbf340db12ad30d39635a716b52eef6dfb690c937fc24fafd7f0031036b03 Read the full POSIX action and its handler for the inherited ignore comparison in install_trap.
        fn read_action(&mut self, signal: i32) -> Result<(libc::sigaction, usize)> {
            unsafe {
                let mut previous: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(signal, std::ptr::null(), &mut previous) != 0 {
                    return Err(io::Error::last_os_error().into());
                }
                Ok((previous, previous.sa_sigaction))
            }
        }

        // verus-boundary 9576d1f136d986cd5c6c9931e90a5abbcae933b0cce56aff2781432c4b3d9334 Install the restartable interrupt handler and return the POSIX result to install_trap.
        fn set_handler(&mut self, signal: i32) -> Result<()> {
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = interrupt_install as *const () as libc::sighandler_t;
                action.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut action.sa_mask);
                if libc::sigaction(signal, &action, std::ptr::null_mut()) != 0 {
                    return Err(io::Error::last_os_error().into());
                }
            }
            Ok(())
        }

        // verus-boundary 6641a47f0c35c5e3763bb3de53ca164f4d2e2fa5bb11feb66d6e391a2089ffd2 Submit the exact saved POSIX action supplied by restore_traps and observe syscall success.
        fn restore_action(&mut self, signal: i32, previous: libc::sigaction) -> bool {
            unsafe { libc::sigaction(signal, &previous, std::ptr::null_mut()) == 0 }
        }
    }

    struct InstallTraps(Vec<(libc::c_int, libc::sigaction)>);

    impl InstallTraps {
        // verus-boundary cd182fd414df260d2b79b0660509579ec324afa88803d21d1ce1cd6c75c7e98c Supply POSIX signals and SIG_IGN to install_traps and own its successful stack for Drop.
        fn install() -> Result<Self> {
            super::install_traps(
                &mut PosixSignals,
                [libc::SIGHUP, libc::SIGINT, libc::SIGTERM],
                libc::SIG_IGN,
            )
            .map(Self)
        }
    }

    impl Drop for InstallTraps {
        // verus-boundary 4347773a8d058a4b853176a4af9ba37acd13d4d5e2d10c76c9ad40b62361a9b2 Pass the retained stack to restore_traps on native scope exit.
        fn drop(&mut self) {
            super::restore_traps(&mut PosixSignals, &mut self.0);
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

    // verus-boundary 85be094a5f42f1e23fb09fb403576e6d8f9413b22037952411a78c65b6dc4f2e Resolve the installation path and measure its file digest for digest_matches.
    fn verify(path: &Path, expected: &str) -> Result<()> {
        let canonical = path.canonicalize()?;
        let (digest, _) = crate::native::file_identity(&canonical)?;
        asset_identity::require(super::digest_matches(&digest, expected), || {
            Failure::from(format!("SHA-256 mismatch for {}", path.display()))
        })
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

    // verus-boundary 00ca57a295ba36e63bc0687bc04d374d790a3cc1be544436ceb922ce2fea01f7 Connect process stdio, observe Unix errors and PATH entries, and format the result of lookup_error and shell_location.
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
                let macos = cfg!(target_os = "macos");
                let Some(info) = super::lookup_error(missing, denied, macos) else {
                    return Err(error.into());
                };
                let mut program = PathBuf::from(&name);
                if info.search_path {
                    if let Some(path) = env::var_os("PATH").and_then(|path| {
                        env::split_paths(&path)
                            .map(|dir| dir.join(&name))
                            .find(|candidate| root.join(candidate).exists())
                    }) {
                        program = path;
                    }
                }
                let mut message = format!("{}: {}", program.display(), info.reason);
                let entry = env::var_os("CHRONO_PUBLIC_SH_ENTRY");
                if let Some((source, line)) = super::shell_location(
                    macos,
                    entry.as_deref().map(Path::new),
                    definition,
                    source_line,
                ) {
                    let entry = source.display();
                    message = if macos {
                        format!("{entry}: line {line}: {message}")
                    } else {
                        format!("{entry}: {line}: {message}")
                    };
                }
                Err(Failure {
                    status: info.status,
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
        // verus-boundary 33573182671722a6ef5ae7c1367ac549addea267ffbaba95a350aa2eee04ae22 Create via tempfile or mktemp. Decode the latter with shell_bytes and supply the observed parent, prefix and type to scratch_owned.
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
            use std::os::unix::ffi::OsStringExt;
            let path = PathBuf::from(OsString::from_vec(super::shell_bytes(output.stdout)));
            // Only the directory created inside the requested parent may enter recursive cleanup.
            let owned = super::scratch_owned(
                path.parent() == Some(parent),
                path.file_name()
                    .is_some_and(|name| name.as_encoded_bytes().starts_with(prefix.as_bytes())),
                path.symlink_metadata().is_ok_and(|m| m.is_dir()),
            );
            asset_identity::require(owned, || {
                Failure::from("mktemp did not return the requested directory".to_owned())
            })?;
            Ok(Self::Host(path))
        }
    }

    // verus-boundary 1d4ba52d0132bb10b7c272ca1834511ef7e50ceff8b2270c056212234e685f59 Bind report_once to the installer's stderr.
    fn report_error<T>(result: Result<T>) -> Result<T> {
        super::report_once(result, |message| eprintln!("{message}"))
    }
    // verus-boundary 326889a47cb9ed481dddacf18c594b3254312c5c11cf3b2b6c1807df00baaeb6 Supply environment bytes, NotFound and process output to optional_observation and the credential checks.
    fn github_token() -> Result<Option<OsString>> {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let github = env::var_os("GITHUB_TOKEN").unwrap_or_default();
        let gh = env::var_os("GH_TOKEN").unwrap_or_default();
        let selected = super::environment_credential(github.as_bytes(), gh.as_bytes());
        let output;
        let bytes = if selected.is_empty() {
            let login = Command::new("gh")
                .args(["auth", "token", "--hostname", "github.com"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            let Some(observed) = super::optional_observation(
                login.map_err(|e| (e.kind() == io::ErrorKind::NotFound, e)),
            )?
            else {
                return Ok(None);
            };
            output = observed;
            let Some(token) = super::login_credential(output.status.code(), &output.stdout)
                .map_err(str::to_owned)?
            else {
                return Ok(None);
            };
            token
        } else {
            selected
        };
        let valid = super::checked_credential(bytes).map_err(str::to_owned)?;
        Ok(Some(OsString::from_vec(valid.to_vec())))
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

    struct HostPages<'a, 'plan> {
        installer: &'a Installer<'plan>,
        seed: &'a Path,
        repository: &'a str,
        pages: &'a Path,
    }

    impl super::ReleasePages<PathBuf, Failure> for HostPages<'_, '_> {
        // verus-boundary b9e2b914c4d97f9a55517b176567d116e3efc40fcbb7bfa38f4bdecf3043dc5b Invoke curl for the requested page and decode header fields for response_line and page_failure on error.
        fn fetch(&mut self, page: u64) -> Result<PathBuf> {
            use std::io::Seek;
            let repository = self.repository;
            let headers = self.pages.join(format!("{page:020}.headers"));
            let body = self.pages.join(format!("{page:020}.json"));
            let mut curl = Command::new("curl");
            curl.env_remove("GITHUB_TOKEN").env_remove("GH_TOKEN");
            curl.current_dir(&self.installer.root).args([
                "--disable",
                "--proto",
                "=https",
                "--fail",
                "--silent",
                "--show-error",
            ]);
            // The credential is delivered on stdin just as in the original curl invocation.
            let mut input = tempfile::tempfile()?;
            if let Some(token) = &self.installer.token {
                use std::os::unix::ffi::OsStrExt;
                curl.args(["-H", "@-"]);
                input.write_all(b"Authorization: Bearer ")?;
                input.write_all(token.as_bytes())?;
            }
            input.write_all(b"\n")?;
            input.rewind()?;
            curl.arg("-D")
                .arg(&headers)
                .arg("-o")
                .arg(body)
                .arg(format!(
                    "https://api.github.com/repos/{repository}/releases?per_page=100&page={page}"
                ));
            self.installer.export_to(&mut curl, false);
            if let Err(error) = report_error(
                shell_input(
                    &self.installer.root,
                    &mut curl,
                    self.installer.plan.command_lines.get("fetch_page").copied(),
                    None,
                    false,
                    input.into(),
                )
                .and_then(checked_output),
            ) {
                if let Ok(response) = fs::read_to_string(&headers) {
                    let mut current = (None, false);
                    for line in response.lines() {
                        let status = line
                            .starts_with("HTTP/")
                            .then(|| line.split_ascii_whitespace().nth(1));
                        let exhausted = line.split_once(':').is_some_and(|(name, value)| {
                            name.eq_ignore_ascii_case("x-ratelimit-remaining")
                                && value.trim() == "0"
                        });
                        current = super::response_line(current, status, exhausted);
                    }
                    if let Some(message) = super::page_failure(current) {
                        eprintln!("{message}");
                    }
                }
                eprintln!("Failed to read releases for {repository} (page {page}).");
                return Err(error);
            }
            Ok(headers)
        }

        // verus-boundary f06a531dbead0e47997f8e4e71f388f8feb6565f3533265235998a7fe6d2b529 Pass the returned header path to the resolver and decode its output for read_pages.
        fn resolve(&mut self, headers: PathBuf) -> Result<String> {
            let bytes = self.installer.external(
                "page_state",
                Command::new(self.seed)
                    .current_dir(&self.installer.root)
                    .args(["resolve-install-v1", "--page-state"])
                    .arg(headers),
                true,
            )?;
            let text = String::from_utf8_lossy(&bytes);
            Ok(text.trim_end_matches('\n').to_owned())
        }
    }

    impl Installer<'_> {
        // verus-boundary 22ca1f37c12928d526cf9bddde0eb3a7057a56aeb2a533fe964b6d44ed7f80ce Set the working directory and request the two direct mise bindings through export_to.
        fn mise(&self) -> Command {
            let mut command = Command::new("mise");
            command.current_dir(&self.root);
            self.export_to(&mut command, true);
            command
        }
        // verus-boundary 6b2b04de6a451cb6aadbed3385cb19db22e0bdfb1c335392bdc7a3104030eb95 Bind the selected settings call to command_path and return the actual captured bytes.
        fn disabled_tools(&self) -> Result<Vec<u8>> {
            let args = ["settings", "get", "disable_tools"];
            super::command_path(
                super::observe_initial_command(
                    self.plan.selection == Selection::HostReceipt,
                    self.plan.mise_settings_line.is_some(),
                ),
                &args,
                |args| self.host_command("mise", args, self.plan.mise_settings_line),
                |args| checked(self.mise().args(args), true),
            )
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

        // verus-boundary e7961f35b064a0a7f266a71db2473f0fcce354645c5b163b817ec3992b8bf4dc Attach the source location selected by declared_site to the observed command's stream handles.
        fn shell_step(
            &self,
            step: &str,
            command: &mut Command,
            capture: bool,
        ) -> Result<std::process::Output> {
            let definition = self
                .plan
                .channel_definition
                .as_deref()
                .filter(|_| super::declared_site(step));
            self.export_to(command, false);
            shell_input(
                &self.root,
                command,
                self.plan.command_lines.get(step).copied(),
                definition,
                capture,
                Stdio::inherit(),
            )
        }

        // verus-boundary 5c938cff3269d241fcc323f51764290653297153cb3bed13c8b5328c73b98e7f Apply only the variable names and byte strings selected by child_paths.
        fn export_to(&self, command: &mut Command, direct_mise: bool) {
            if let Some(paths) = super::child_paths(
                direct_mise,
                self.environment_exported,
                &self.ignored,
                &self.trusted,
            ) {
                command.envs(paths);
            }
        }

        // verus-boundary 58881fd0d35cdffc1e2c67cd69abb2b25ffd6f1c6ce29852ec3be0e9f5bec35a Supply the Command and its captured streams to the selected command_path implementation.
        fn external(&self, step: &str, command: &mut Command, capture: bool) -> Result<Vec<u8>> {
            super::command_path(
                self.plan.observes_command(step),
                command,
                |cmd| checked_output(self.shell_step(step, cmd, capture)?),
                |cmd| checked(cmd, capture),
            )
        }
        // verus-boundary a0fe2467cc192715b48b43759b412e53cb6f36b7a82c82ddee9b4e203f1cfb63 Supply PATH metadata to command_file and hash the file via command_path. Decode digest_field after shell_bytes for digest_matches.
        fn verify_file(&self, path: &Path, expected: &str) -> Result<()> {
            super::command_path(
                self.plan.observes_command("digest_shasum"),
                path,
                |path| {
                    use std::os::unix::fs::PermissionsExt;
                    let search = env::var_os("PATH").unwrap_or_default();
                    let sha256sum = env::split_paths(&search).any(|dir| {
                        self.root
                            .join(dir)
                            .join("sha256sum")
                            .metadata()
                            .is_ok_and(|m| super::command_file(m.is_file(), m.permissions().mode()))
                    });
                    let (mut command, step) = super::command_path(
                        sha256sum,
                        (),
                        |()| (Command::new("sha256sum"), "digest_sha256sum"),
                        |()| {
                            let mut cmd = Command::new("shasum");
                            cmd.args(["-a", "256"]);
                            (cmd, "digest_shasum")
                        },
                    );
                    self.export_to(&mut command, false);
                    let bytes = checked_output(shell_input(
                        &self.root,
                        &mut command,
                        self.plan.command_lines.get(step).copied(),
                        None,
                        true,
                        fs::File::open(path)?.into(),
                    )?)?;
                    let output = super::shell_bytes(bytes);
                    let digest = String::from_utf8_lossy(super::digest_field(&output));
                    asset_identity::require(super::digest_matches(&digest, expected), || {
                        Failure::from(format!("SHA-256 mismatch for {}", path.display()))
                    })
                },
                |path| verify(path, expected),
            )
        }
        // verus-boundary fb3c0bedac76f5637d90f6c5a564f6e14cb5a31834c9bc15a9cd9b65919a158f Invoke mise which at which_site and pass the Unix path bytes returned by shell_bytes to PathBuf.
        fn which(&self, name: &str, staged: bool) -> Result<PathBuf> {
            let mut command = self.mise();
            if staged {
                command.arg("-C").arg(self.work.path());
            }
            let bytes = self.external(
                super::which_site(staged),
                command.arg("which").arg(name),
                true,
            )?;
            use std::os::unix::ffi::OsStringExt;
            Ok(PathBuf::from(OsString::from_vec(super::shell_bytes(bytes))))
        }
        // verus-boundary 8099aa1d6b93051516c661602d497e3d2f3a2c94783d03e6fbef906a84d6eefc Create the host directory, supply the read_pages adapter and format pagination errors.
        fn host_pages(&self, seed: &Path, repository: &str, pages: &Path) -> Result<()> {
            self.file_command("pages", Command::new("mkdir").arg(pages))?;
            let mut source = HostPages {
                installer: self,
                seed,
                repository,
                pages,
            };
            super::read_pages(&mut source).map_err(|fault| match fault {
                super::PageError::Command(error) => error,
                super::PageError::Invalid(state) => {
                    format!("Unexpected release page state: {state}").into()
                }
                super::PageError::Overflow => "Release page count overflow".to_owned().into(),
            })
        }
        // verus-boundary 6c4ddfed8db885aa92168f44689eaa7bff55a53398672d21a3636f089eab5555 Supply resolver assets in Linux, macOS order to selected_checksums. Bind scratch, files and commands to prepare_seed, page_directory, page_inputs and write_recipe.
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
                let (digest, _) = super::selected_checksums(
                    self.platform,
                    &resolver.linux_sha256,
                    &resolver.macos_sha256,
                );
                self.token = super::prepare_seed(
                    || {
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
                        )
                        .map(|_| ())
                    },
                    || self.verify_file(&executable, digest),
                    github_token,
                    || {
                        use std::os::unix::fs::PermissionsExt;
                        if self.plan.observes_command("executable") {
                            self.file_command(
                                "executable",
                                Command::new("chmod").arg("700").arg(&executable),
                            )
                        } else {
                            fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))
                                .map_err(Into::into)
                        }
                    },
                )?;
            }
            let downloads = self.downloads.as_ref().unwrap().path();
            let seed = downloads.join("chrono-host-release");
            let (owner, repo) = tool
                .repository
                .split_once('/')
                .ok_or_else(|| Failure::from("Invalid release repository".to_owned()))?;
            let key = super::page_directory(owner, repo)
                .ok_or_else(|| Failure::from("Invalid release repository".to_owned()))?;
            let pages = downloads.join(key);
            let inputs = super::page_inputs(
                pages.is_dir(),
                self.plan.observes_command("pages"),
                || self.host_pages(&seed, &tool.repository, &pages),
                || {
                    let mut request = Command::new(&seed);
                    request
                        .current_dir(&self.root)
                        .args(["resolve-install-v1", "--download-pages", &tool.repository])
                        .arg(&pages);
                    if let Some(token) = &self.token {
                        request.env("GITHUB_TOKEN", token);
                    }
                    checked(&mut request, false).map(|_| ())
                },
                || {
                    let mut inputs = fs::read_dir(&pages)?
                        .map(|entry| entry.map(|e| e.path()))
                        .collect::<io::Result<Vec<_>>>()?;
                    inputs.retain(|p| p.extension().is_some_and(|x| x == "json"));
                    inputs.sort();
                    Ok(inputs)
                },
            )?;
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
            super::write_recipe(
                refresh,
                command,
                |mut command| {
                    // Both shell redirections take effect before their command is launched.
                    // Keep its partial output visible until the installer's existing trap cleans up.
                    let intermediate = self.work.path().join("release.toml");
                    let plain = fs::File::create(&intermediate)?;
                    self.export_to(&mut command, false);
                    checked_output(shell_io(
                        &self.root,
                        &mut command,
                        self.plan.command_lines.get("resolve").copied(),
                        None,
                        Stdio::inherit(),
                        plain.into(),
                    )?)?;
                    Ok(intermediate)
                },
                |intermediate| {
                    let manifest = fs::OpenOptions::new().append(true).open(&self.manifest)?;
                    let directory = downloads.file_name().unwrap().to_string_lossy();
                    let expression =
                        format!(r#"s|", checksum = |?request={directory}", checksum = |"#);
                    let mut sed = Command::new("sed");
                    sed.arg(expression).arg(&intermediate);
                    self.export_to(&mut sed, false);
                    checked_output(shell_io(
                        &self.root,
                        &mut sed,
                        self.plan.command_lines.get("refresh_recipe").copied(),
                        None,
                        Stdio::inherit(),
                        manifest.into(),
                    )?)
                    .map(|_| ())
                },
                |mut command| self.external("resolve", &mut command, true),
                |bytes| {
                    fs::OpenOptions::new()
                        .append(true)
                        .open(&self.manifest)?
                        .write_all(&bytes)
                        .map_err(Into::into)
                },
            )
        }
        // verus-boundary 35631bc3086abdb43574ae22d1b23b97378865ac0b99901cd2255ad499d3f8ea Observe the accepted fixed file, TOML and mise fields for recipe and read_selection. Stage rows admitted by receipt_line and claim_receipt_key before append_selection.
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
            let fixed_text = match (fixed.as_ref(), self.plan.command_lines.get("fixed_pins")) {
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
            let mut checksums = if self.environment_exported {
                Some(fs::File::create(self.work.path().join("checksums"))?)
            } else {
                None
            };
            let mut receipt_keys = BTreeSet::new();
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
                let has_fixed = if super::collect_fixed_table(
                    disabled,
                    self.channel.is_some(),
                    self.plan.command_lines.contains_key("fixed_table"),
                ) {
                    match fixed.as_ref() {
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
                let receipt =
                    super::receipt_line(self.plan.selection == Selection::MiseOverlay, &selector);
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
                if receipt
                    && !super::claim_receipt_key(
                        &mut receipt_keys,
                        &tool.command,
                        self.receipt_inputs.is_some(),
                    )
                {
                    return fail(format!("Conflicting receipt key: {}", tool.command));
                }
                let (selected, row) = super::read_selection(
                    &tool.command,
                    self.platform,
                    self.other,
                    receipt,
                    value,
                )?;
                if let (Some(line), true) = (&row, self.environment_exported) {
                    fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(self.work.path().join("versions.toml"))?
                        .write_all(line.as_bytes())?;
                }
                if let Some(checksums) = &mut checksums {
                    writeln!(checksums, "{} {}", selected.name, selected.expected)?;
                }
                super::append_selection(&mut self.selected, &mut self.receipt, selected, row);
            }
            Ok(())
        }
        // verus-boundary ef83488b21242318922aec552bfea40cafe9fad81a934443ba72212f705caf48 Build the selected and remaining mise process arguments for install_commands.
        fn install(&self) -> Result<()> {
            super::install_commands(
                self.selected.len(),
                || {
                    let mut command = self.mise();
                    command.arg("-C").arg(self.work.path()).arg("install");
                    for tool in &self.selected {
                        command.arg(format!("http:{}@{}", tool.name, tool.version));
                    }
                    self.external("install_selected", &mut command, false)
                        .map(|_| ())
                },
                || {
                    self.external(
                        "install_remaining",
                        self.mise().arg("-C").arg(self.work.path()).arg("install"),
                        false,
                    )
                    .map(|_| ())
                },
            )
        }
        // verus-boundary 1a4ad5afa728b287f6c660c6ae185ba7dddc585af2a4a4934c91620951ccb819 Read installed paths and digests with checked_map and persist paths selected by record_selected_path.
        fn verify(&mut self) -> Result<()> {
            let paths = super::checked_map(&self.selected, |tool| {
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
                Ok::<_, Failure>((tool.name.clone(), path))
            })?;
            self.verified.extend(paths);
            Ok(())
        }
        // verus-boundary 4c064ad283ce1606c9dd16e91ec7deff12b50f4925c840590e98fb379b169412 Supply live input identities to stamp_receipt and file operations to publication and publish_selected.
        fn publish(&mut self) -> Result<()> {
            if let Some(inputs) = &self.receipt_inputs {
                let pins = self.config_dir.join("chrono-harness.toml");
                let pins_sha256 = hex::encode(Sha256::digest(&inputs.pins));
                if super::stamp_receipt(
                    self.receipt.is_empty(),
                    &pins_sha256,
                    &inputs.request_sha256,
                    &crate::native::file_identity(&pins)?.0,
                    &crate::native::file_identity(&inputs.request_path)?.0,
                )
                .map_err(str::to_owned)?
                {
                    self.receipt.push_str(&format!(
                        "_chrono_pins_sha256 = \"{}\"\n_chrono_request_sha256 = \"{}\"\n",
                        pins_sha256, inputs.request_sha256
                    ));
                }
            }
            // verus-boundary 62a3aa77c9f3658c5a37611560884187fd97fb74b79a84083e2d8aea55fd168d Classify the file removal error as NotFound or other for optional_observation.
            fn remove(path: &Path) -> Result<()> {
                super::optional_observation(
                    fs::remove_file(path).map_err(|e| (e.kind() == io::ErrorKind::NotFound, e)),
                )?;
                Ok(())
            }
            validate_target(&self.root, self.plan.selection)?;
            let legacy = self.config_dir.join("zz-chrono-harness-resolved.toml");
            let size = (self.plan.selection == Selection::MiseOverlay)
                .then(|| self.manifest.metadata().map(|m| m.len()))
                .transpose()?;
            let directory = self.root.join(".chrono-harness/state/tool-selection");
            let receipt = directory.join("versions.toml");
            super::publish_selected(
                super::publication(size, self.receipt.is_empty()),
                |choice| match choice {
                    super::Publish::RemoveOverlay => {
                        if self.plan.observes_command("remove_empty") {
                            self.file_command(
                                "remove_empty",
                                Command::new("rm").arg("-f").arg(&legacy),
                            )
                        } else {
                            remove(&legacy)
                        }
                    }
                    super::Publish::WriteOverlay => {
                        if self.plan.observes_command("publish") {
                            self.file_command(
                                "publish",
                                Command::new("mv")
                                    .arg("-f")
                                    .arg(&self.manifest)
                                    .arg(&legacy),
                            )
                        } else {
                            fs::rename(&self.manifest, &legacy)?;
                            Ok(())
                        }
                    }
                    super::Publish::RemoveReceipt => {
                        if self.plan.observes_command("remove_empty") {
                            self.file_command(
                                "remove_empty",
                                Command::new("rm").arg("-f").arg(&receipt),
                            )
                        } else {
                            remove(&receipt)
                        }
                    }
                    super::Publish::WriteReceipt => {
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
                        Ok(())
                    }
                },
                || {
                    if self.plan.observes_command("remove_legacy") {
                        self.file_command(
                            "remove_legacy",
                            Command::new("rm").arg("-f").arg(&legacy),
                        )
                    } else {
                        remove(&legacy)
                    }
                },
            )
        }
        // verus-boundary 39c9741739a76f7b531332f38a156b124ad0131b5a085adc0b26367d432b28c2 Supply registry observations, Unix metadata and command outputs to checked_map, bind_target, binding, command_file and shell_bytes. Perform the link selected by bind_path.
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
                            .is_ok_and(|m| super::command_file(m.is_file(), m.permissions().mode()))
                    })
                    .unwrap_or_default();
                // The substitution is an argument to the shell's record function. Its stdout
                // is recorded even when realpath exits unsuccessfully.
                let bytes = report_error(self.shell_step(
                    "record_mise",
                    Command::new("realpath").arg(found),
                    true,
                ))
                .map(|output| output.stdout)
                .unwrap_or_default();
                fs::write(
                    self.work.path().join("mise.path"),
                    super::shell_bytes(bytes),
                )?;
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
            super::checked_map(programs, |name| {
                let destination = bin.join(name);
                super::bind_target(name.as_bytes(), || {
                    fs::symlink_metadata(&destination)
                        .ok()
                        .map(|m| m.file_type().is_symlink())
                })
                .map_err(|error| match error {
                    super::BindError::Invalid => {
                        format!("Invalid registered executable: .chrono-harness/bin/{name}")
                    }
                    super::BindError::Occupied => {
                        format!("Cannot bind the installed tool over .chrono-harness/bin/{name}")
                    }
                })?;
                let recorded = self.work.path().join(format!("{name}.path"));
                let path: Result<PathBuf> = match super::binding(
                    self.plan.observes_command("verified_path") && recorded.is_file(),
                    name,
                    self.plan.selection == Selection::MiseOverlay,
                    self.plan.command_lines.contains_key("record_mise"),
                    self.verified.get(name),
                ) {
                    super::Binding::Recorded => {
                        use std::os::unix::ffi::OsStringExt;
                        self.external("verified_path", Command::new("cat").arg(recorded), true)
                            .map(|bytes| {
                                PathBuf::from(OsString::from_vec(super::shell_bytes(bytes)))
                            })
                    }
                    super::Binding::Search => {
                        let search = env::var_os("PATH").unwrap_or_default();
                        let located = env::split_paths(&search)
                            .map(|dir| dir.join(name))
                            .find(|p| p.is_file())
                            .ok_or_else(|| "missing mise executable".to_owned())?;
                        located.canonicalize().map_err(Into::into)
                    }
                    super::Binding::Verified(path) => Ok(path.clone()),
                    super::Binding::Which => self.which(name, false),
                };
                super::bind_path(
                    path,
                    self.plan.observes_command("link"),
                    |path| {
                        self.file_command(
                            "link",
                            Command::new("ln")
                                .arg("-sfn")
                                .arg(path)
                                .arg(Path::new(".chrono-harness/bin").join(name)),
                        )
                    },
                    |path| {
                        let link = self.work.path().join("binding");
                        symlink(path, &link)?;
                        fs::rename(&link, destination)?;
                        Ok(())
                    },
                )
            })
            .map(|_| ())
        }
    }
    impl Transaction<Step, Failure> for Installer<'_> {
        // verus-boundary df29f0b805c334b3bd11f3ec02f5b31f33f59ca4c201a2a82d2c4f8f8cce236b Observe interruptions and invoke the one installer operation requested by run_transaction.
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

    /// Use the same ordered map adapter as the host registry. Sorting the
    /// declaration keys could move a companion ahead of its primary tool.
    #[serde_with::serde_as]
    #[derive(Deserialize)]
    struct ActionPin {
        #[serde_as(as = "serde_with::Map<_, _>")]
        tools: Vec<(String, ActionTool)>,
    }

    // verus-boundary 82d980caa70a79af6f143d20ffae607a56a005b9201463834f6e991d156db0f6 Supply the OS variable read, including missing or non-Unicode input, to action_setting.
    fn action_env(key: &str) -> Result<String> {
        super::action_setting(key, env::var(key))
    }

    // verus-boundary d816c05bbd7f81385af2f90cbd2e31c8d907b9c2f1c8bce5beca9ce63d90131c Read runner environment variables and translate action_platform to the recipe key or unsupported diagnostic.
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

    // verus-boundary aca09559f36154fffb39131711bc6ba0598c5d8542f97449d07c0a57ad66d343 Supply ordered TOML, platform lookup, prefix and set membership to component_asset and append_tool. Bind checked_map, digest_matches and selected_executable to real files.
    fn install_action_program(
        program: &str,
        contents: &str,
        platform: &str,
        repository: Option<&str>,
    ) -> Result<(PathBuf, bool)> {
        use std::os::unix::fs::PermissionsExt;
        let recipe: ActionPin = toml::from_str(contents).map_err(|e| e.to_string())?;
        use super::ToolError;
        let prefix = repository.map(|repo| format!("https://github.com/{repo}/releases/download/"));
        let mut binaries = BTreeSet::new();
        let mut selected = Vec::new();
        for (_, row) in &recipe.tools {
            let asset = row.platforms.get(platform);
            let release = prefix.as_ref().zip(asset).and_then(|(prefix, asset)| {
                let suffix = asset.url.strip_prefix(prefix)?;
                Some(super::component_asset(
                    suffix
                        .split_once('/')
                        .map(|(tag, file)| (tag.as_bytes(), file.as_bytes())),
                    asset.checksum.strip_prefix("sha256:").map(str::as_bytes),
                    binaries.insert(row.bin.as_str()),
                ))
            });
            super::append_tool(
                &mut selected,
                &row.bin,
                asset,
                repository.is_some(),
                release,
            )
            .map_err(|error| match error {
                ToolError::Name => format!("invalid release name: {:?}", row.bin),
                ToolError::Platform => {
                    format!("{} has no fixed release asset for {platform}", row.bin)
                }
                ToolError::Repository => {
                    "asset outside its registered release repository".to_owned()
                }
                ToolError::Asset => "invalid or duplicate registered component asset".to_owned(),
            })?;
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
        super::checked_map(&selected, |(name, asset)| {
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
            if !super::digest_matches(&asset.checksum, &format!("sha256:{actual}")) {
                return Err(Failure {
                    status: 1,
                    message: None,
                });
            }
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755))?;
            Ok(())
        })?;
        let executable = directory.join(program);
        let info = fs::metadata(&executable).ok();
        let usable = super::selected_executable(
            program.as_bytes(),
            info.as_ref().is_some_and(fs::Metadata::is_file),
            info.is_some_and(|m| m.permissions().mode() & 0o111 != 0),
        );
        Ok((executable, usable))
    }

    // verus-boundary 8f3247ca6f6f355a76c67d4d2d564e15e38097cc7898bb2f4b74cde089574383 Decode the action arguments and append the output files specified by action_output.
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

    // verus-boundary 0ec68a0af23f63980dfed55cc3cf0b086336a2d637813fedc2dbc8a858ac5c65 Supply decoded fields, prefix and map observations to registration and store the admitted binding.
    fn registered_components(bindings: Bindings) -> Result<BTreeMap<String, ComponentBinding>> {
        use super::RegistrationError;
        use std::collections::btree_map::Entry;
        let mut registry = BTreeMap::new();
        let mut variables = BTreeSet::new();
        for row in bindings.components {
            let entry = registry.entry(row.repository.clone());
            super::registration(
                row.repository
                    .strip_prefix("chrono-harness/")
                    .map(str::as_bytes),
                row.program.as_bytes(),
                row.environment.as_bytes(),
                row.environment.starts_with("CHRONO_CI_"),
                row.environment.ends_with("_EXECUTABLE"),
                variables.insert(row.environment.clone()),
                matches!(entry, Entry::Vacant(_)),
            )
            .map_err(|reason| match reason {
                RegistrationError::Source => {
                    format!("unexpected component repository {}", row.repository)
                }
                RegistrationError::Fields => {
                    "invalid or duplicate component registration".to_owned()
                }
                RegistrationError::Repository => "duplicate component repository".to_owned(),
            })?;
            entry.or_insert(row);
        }
        Ok(registry)
    }

    // verus-boundary 73b9ece1fe45be8f4c00b2875e11cec1e16dc629f4338c34afea95795870aac1 Supply YAML steps, registry and membership observations to publication_step, selected_component, output_binding, record_component and match_environment.
    fn fixed_plan<'a>(
        action: &Composite,
        registry: &'a BTreeMap<String, ComponentBinding>,
    ) -> Result<Vec<(&'a ComponentBinding, String)>> {
        let Some((publish, components)) =
            super::publication_step(&action.runs.steps, |step| match step {
                CompositeStep::Publish(publish) => Some(publish),
                CompositeStep::Component(_) => None,
            })
        else {
            return fail("expected fixed components followed by their environment mapping");
        };
        asset_identity::require(
            super::composite_layout(
                &action.runs.using,
                &publish.shell,
                components.len(),
                publish.env.len(),
            ),
            || Failure::from("invalid fixed component action structure".to_owned()),
        )?;
        let mut ids = BTreeSet::new();
        let mut variables = BTreeSet::new();
        let mut expected_writes = Vec::with_capacity(components.len());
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
            asset_identity::require(
                super::selected_component(
                    step.id.as_bytes(),
                    oid.as_bytes(),
                    ids.insert(&step.id),
                    variables.insert(&binding.environment),
                ),
                || Failure::from("invalid or duplicate fixed component selection".to_owned()),
            )?;
            let expression = format!("${{{{ steps.{}.outputs.executable }}}}", step.id);
            if !super::output_binding(publish.env.get(&binding.environment), &expression) {
                return fail(format!(
                    "unexpected historical binding for {}",
                    binding.environment
                ));
            }
            super::record_component(
                &mut plan,
                &mut expected_writes,
                (binding, oid.to_owned()),
                &binding.environment,
            );
        }
        let lines: Vec<_> = publish.run.lines().take(components.len() + 1).collect();
        if !super::match_environment(&expected_writes, &lines) {
            return fail("unsupported historical environment publication");
        }
        Ok(plan)
    }

    // verus-boundary fecfe48294bd6ed604586ff33eafd9320fcb8c7d56f50885dea5c028f549b7a9 Read YAML fields for lock_workflow, lock_references, lock_host and component_pin. Supply the repository to pin_result in checked_map order.
    fn check_component_lock(
        path: &str,
        workflow: &str,
        plan: &[(&ComponentBinding, String)],
    ) -> Result<()> {
        use serde_yaml_ng::Value;
        let lock: Value = serde_yaml_ng::from_slice(&fs::read(path)?)
            .map_err(|_| "invalid GitHub Actions lock".to_owned())?;
        let uses = super::lock_workflow(
            lock["version"].as_str(),
            lock["workflows"][workflow].as_sequence().map(Vec::as_slice),
        )
        .map_err(|message| Failure::from(message.to_owned()))?;
        super::checked_map(plan, |(binding, oid)| {
            let key = format!("{}@{oid}", binding.repository);
            let record = &lock["dependencies"][&key];
            let references = super::lock_references(uses, &key, Value::as_str);
            super::pin_result(
                super::component_pin(
                    references,
                    (record["owner_id"].as_u64(), record["repo_id"].as_u64()),
                    (binding.owner_id, binding.repo_id),
                    super::lock_host(record.get("hostname").map(Value::as_str)),
                    record["commit"]
                        .as_str()
                        .and_then(|value| value.strip_prefix("sha1-")),
                    oid,
                ),
                &binding.repository,
            )
        })?;
        Ok(())
    }

    // verus-boundary 74e3904942349ad115a89f5cbfdf5f9c8f068c0f31267a29fa9e24789c9eb837 Read fixed_args inputs and supply the selected plan, platform and recipe directory to install_fixed_plan after lock checks.
    pub fn run_fixed_components(args: &[String]) -> Result<()> {
        let locked = super::fixed_args(args).map_err(|e| Failure::from(e.to_owned()))?;
        let action_path = &args[1];
        let bindings_path = &args[3];
        let lock = locked.then(|| (&args[5], &args[7]));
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
        super::install_fixed_plan(&mut ComponentInstaller { recipes, platform }, &components)
    }

    struct ComponentInstaller {
        recipes: PathBuf,
        platform: &'static str,
    }

    impl super::FixedInstall<(&ComponentBinding, String), Failure> for ComponentInstaller {
        // verus-boundary a97baa710654623cfe725ee5e5c613816fad1c3c6749b7211d197df82d4eff9e Fetch and retain one fixed recipe, then supply executable metadata and UTF-8 observations to component_row.
        fn install_one(&mut self, (binding, oid): &(&ComponentBinding, String)) -> Result<String> {
            let url = format!(
                "https://raw.githubusercontent.com/{}/{oid}/mise.toml",
                binding.repository
            );
            let recipe = self.recipes.join(format!("{}-{oid}.toml", binding.program));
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
                self.platform,
                Some(&binding.repository),
            )?;
            super::component_row(
                usable,
                &binding.program,
                &binding.environment,
                executable.to_str(),
            )
        }

        // verus-boundary 0b396dace9f5cc59f5923d52b3d40e153919d0b7a97de112d5330f486ea3eacb Append the complete install_fixed_plan payload to GITHUB_ENV and report the OS result.
        fn append_rows(&mut self, rows: &str) -> Result<()> {
            fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(action_env("GITHUB_ENV")?)?
                .write_all(rows.as_bytes())?;
            Ok(())
        }
    }

    // verus-boundary 6e87cbf30d8763471ad6ec4bcc48c008cd53bdc81ad85a0d48766ca81d3cd753 Supply request, files, platform and paths to startup, install_targets, read_registry and mise_paths. Retain the guarded_install signal guard through finish_install and perform the selected removals.
    pub fn run(args: &[String]) -> Result<()> {
        let Some(request) = super::install_request(args) else {
            return fail("expected install-mise --host-root ROOT --request PATH");
        };
        let root = Path::new(request.host).canonicalize()?;
        let request_root = Path::new(request.request_root).canonicalize()?;
        let input = crate::member_path(&request_root, request.member)?;
        let request_bytes = fs::read(&input)?;
        let plan: Plan = serde_json::from_slice(&request_bytes).map_err(|e| e.to_string())?;
        if !super::validates_request(
            plan.bind_receipt_inputs,
            plan.selection == Selection::Receipt,
        ) {
            return fail("bind_receipt_inputs requires receipt selection.");
        }
        let foreign = match &plan.foreign_startup {
            Some(startup) if crate::member_path(&root, &startup.installed_request)? != input => {
                Some(startup)
            }
            _ => None,
        };
        if super::startup(foreign, plan.tools.len(), |startup| {
            super::check_startup_files(&mut SourceFiles {
                host: &root,
                sites: startup.sources.iter(),
            })
        })? {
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
            super::installation_platform(env::consts::OS, env::consts::ARCH)
        };
        let Some((platform, machine, other)) = super::install_targets(selected) else {
            return fail("Unsupported installation platform.");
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
        use std::os::unix::ffi::OsStringExt;
        let (ignored, trusted) = super::mise_paths(
            env::var_os("MISE_IGNORED_CONFIG_PATHS")
                .unwrap_or_default()
                .into_vec(),
            env::var_os("MISE_TRUSTED_CONFIG_PATHS")
                .unwrap_or_default()
                .into_vec(),
            config_dir
                .join("zz-chrono-harness-resolved.toml")
                .into_os_string()
                .into_vec(),
            config_dir
                .join("selected-chrono-harness.toml")
                .into_os_string()
                .into_vec(),
            work.path().as_os_str().to_owned().into_vec(),
            plan.selection == Selection::MiseOverlay,
        );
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
            ignored: OsString::from_vec(ignored),
            trusted: OsString::from_vec(trusted),
            environment_exported: false,
            manifest,
            receipt: String::new(),
            receipt_inputs,
            programs,
            selected: Vec::new(),
            verified: BTreeMap::new(),
        };
        let shell_scratch = matches!(&installer.work, ScratchDirectory::Host(_));
        let (_traps, result) = super::guarded_install(shell_scratch, InstallTraps::install, || {
            let result = asset_identity::run_transaction(&steps(), &mut installer).map(|_| ());
            command_status(0).and(result)
        });
        super::finish_install(
            shell_scratch,
            result,
            |message| eprintln!("{message}"),
            installer.work.path(),
            installer.downloads.as_ref().map(ScratchDirectory::path),
            |kind, path| {
                let step = match kind {
                    super::Scratch::Work => "cleanup_work",
                    super::Scratch::Downloads => "cleanup_downloads",
                };
                installer.file_command(step, Command::new("rm").args(["-rf", "--"]).arg(path))
            },
        )
    }
}
