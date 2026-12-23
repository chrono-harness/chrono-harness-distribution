//! Lifecycle of the native installer's own staging area.
#![allow(unexpected_cfgs)]
#[cfg(not(verus_keep_ghost))]
use verus_builtin_macros::verus;
#[cfg(verus_keep_ghost)]
use vstd::{prelude::*, string::StringSliceAdditionalSpecFns};

verus! {
pub open spec fn suffix_byte(b: u8, letters: bool) -> bool {
    48 <= b <= 57 || letters && (65 <= b <= 90 || 97 <= b <= 122)
}

fn valid_suffix(s: &[u8], letters: bool) -> (ok: bool)
    ensures ok == (forall|i: int| 0 <= i < s.len() ==> suffix_byte(#[trigger] s@[i], letters)),
{
    let mut i = 0;
    while i < s.len()
        invariant i <= s.len(),
            forall|j: int| 0 <= j < i ==> suffix_byte(#[trigger] s@[j], letters),
        decreases s.len() - i,
    {
        let b = s[i];
        let digit = 48 <= b && b <= 57;
        let letter = (65 <= b && b <= 90) || (97 <= b && b <= 122);
        if !(digit || letters && letter) { return false; }
        i += 1;
    }
    true
}

pub fn valid_stage_id(id: &[u8]) -> (ok: bool)
    ensures ok == (id.len() == 16
        && forall|i: int| 0 <= i < id.len() ==> suffix_byte(#[trigger] id@[i], true)),
{
    id.len() == 16 && valid_suffix(id, true)
}

pub fn removable_stage_member(regular: bool, fixed: bool, number: Option<&[u8]>) -> (ok: bool)
    ensures ok == (regular && (fixed || match number {
        None => false,
        Some(s) => s.len() > 0 && forall|i: int| 0 <= i < s.len()
            ==> suffix_byte(#[trigger] s@[i], false),
    })),
{
    regular && (fixed || match number {
        None => false,
        Some(digits) => !digits.is_empty() && valid_suffix(digits, false),
    })
}

/// Compare raw directory entries without assuming OS names are UTF-8.
fn suffix<'a>(name: &'a [u8], prefix: &[u8]) -> (tail: Option<&'a [u8]>)
    ensures ({
        let matches = name.len() >= prefix.len() && name@.take(prefix.len() as int) == prefix@;
        match tail {
            Some(rest) => matches && rest@ == name@.skip(prefix.len() as int),
            None => !matches,
        }
    }),
{
    if name.len() < prefix.len() { return None; }
    let (head, rest) = name.split_at(prefix.len());
    if same_adoption_contents(head, prefix) { Some(rest) } else { None }
}

pub open spec fn stage_candidate(name: Seq<u8>) -> bool {
    let prefix = "stage-".spec_bytes();
    let tail = name.skip(prefix.len() as int);
    name.len() >= prefix.len() && name.take(prefix.len() as int) == prefix
        && tail.len() == 16 && forall|i:int| 0 <= i < 16 ==> suffix_byte(#[trigger] tail[i], true)
}

pub fn stage_name(name: &[u8]) -> (valid: bool)
    ensures valid == stage_candidate(name@),
{
    match suffix(name, "stage-".as_bytes()) {
        Some(id) => valid_stage_id(id),
        None => false,
    }
}

pub open spec fn numbered(name: Seq<u8>, prefix: Seq<u8>) -> bool {
    let tail = name.skip(prefix.len() as int);
    name.len() > prefix.len() && name.take(prefix.len() as int) == prefix
        && forall|i:int| 0 <= i < tail.len() ==> 48 <= #[trigger] tail[i] <= 57
}

fn numbered_member(name: &[u8], prefix: &[u8]) -> (ok: bool)
    ensures ok == numbered(name@, prefix@),
{
    match suffix(name, prefix) {
        Some(id) => !id.is_empty() && removable_stage_member(true, false, Some(id)),
        None => false,
    }
}

pub fn stage_file(name: &[u8], regular: bool) -> (remove: bool)
    ensures remove == (regular && (
        name@ == "release.json".spec_bytes() || name@ == "lock".spec_bytes()
        || name@ == "launcher".spec_bytes() || numbered(name@, "backup-".spec_bytes())
        || numbered(name@, "payload-".spec_bytes()))),
{
    regular && (same_adoption_contents(name, "release.json".as_bytes())
        || same_adoption_contents(name, "lock".as_bytes())
        || same_adoption_contents(name, "launcher".as_bytes())
        || numbered_member(name, "backup-".as_bytes())
        || numbered_member(name, "payload-".as_bytes()))
}

pub fn compare_adoption(exists: bool, replace: bool) -> (compare: bool)
    ensures compare == (exists && !replace),
{
    exists && !replace
}

pub fn same_adoption_contents(previous: &[u8], candidate: &[u8]) -> (same: bool)
    ensures same == (previous@ == candidate@),
{
    if previous.len() != candidate.len() { return false; }
    let mut i = 0;
    while i < previous.len()
        invariant previous.len() == candidate.len(), i <= previous.len(),
            forall|j: int| 0 <= j < i ==> previous[j] == #[trigger] candidate[j],
        decreases previous.len() - i,
    {
        if previous[i] != candidate[i] { return false; }
        i += 1;
    }
    assert(previous@ =~= candidate@);
    true
}

/// No mode is available until the existing regular payload passes verification.
pub fn reuse_payload(verified_mode: Option<u32>) -> (reuse: bool)
    ensures reuse == (verified_mode is Some && verified_mode->Some_0 & 0o111 != 0),
{
    match verified_mode {
        Some(mode) => mode & 0o111 != 0,
        None => false,
    }
}

/// The adapter supplies filesystem observations and operations. A failed save
/// leaves the old destination in place. A failed restore leaves its backup in
/// place. Destinations are protected from cooperating writers by the stage's gate.
pub trait InstallPublication<D, E> {
    spec fn placements(&self) -> Seq<(usize, Result<(), E>)>;
    spec fn reversals(&self) -> Seq<usize>;
    spec fn recovery_errors(&self) -> Seq<E>;

    fn prepare(&mut self, index: usize) -> (result: Result<(D, bool), E>)
        ensures final(self).placements() == old(self).placements(), final(self).reversals() == old(self).reversals(), final(self).recovery_errors() == old(self).recovery_errors();
    fn save(&mut self, index: usize, destination: &D) -> (result: Result<D, E>)
        ensures final(self).placements() == old(self).placements(), final(self).reversals() == old(self).reversals(), final(self).recovery_errors() == old(self).recovery_errors();
    fn place(&mut self, index: usize, destination: &D) -> (result: Result<(), E>)
        ensures final(self).placements() == old(self).placements().push((index, result)),
            final(self).reversals() == old(self).reversals(), final(self).recovery_errors() == old(self).recovery_errors();
    fn clear(&mut self, index: usize, destination: &D) -> (result: Result<(), E>)
        ensures final(self).placements() == old(self).placements(),
            final(self).reversals() == old(self).reversals().push(index),
            final(self).recovery_errors() == append_error(old(self).recovery_errors(), result);
    fn restore(&mut self, index: usize, backup: &D, destination: &D) -> (result: Result<(), E>)
        ensures final(self).placements() == old(self).placements(), final(self).reversals() == old(self).reversals(),
            final(self).recovery_errors() == append_error(old(self).recovery_errors(), result);
}

pub open spec fn append_error<E>(errors: Seq<E>, result: Result<(), E>) -> Seq<E> {
    match result { Ok(_) => errors, Err(error) => errors.push(error) }
}

fn reverse_entry<D, E, P: InstallPublication<D, E>>(
    publication: &mut P, index: usize, destination: &D, backup: &Option<D>,
) -> (result: Result<(), E>)
    ensures final(publication).placements() == old(publication).placements(),
        final(publication).reversals() == old(publication).reversals().push(index),
        final(publication).recovery_errors() == append_error(old(publication).recovery_errors(), result),
{
    publication.clear(index, destination)?;
    match backup {
        Some(saved) => publication.restore(index, saved, destination),
        None => Ok(()),
    }
}

pub fn publish_install<D, E, P: InstallPublication<D, E>>(
    publication: &mut P, count: usize,
) -> (result: Result<(), (E, Vec<E>)>)
    requires old(publication).placements().len() == 0, old(publication).reversals().len() == 0,
        old(publication).recovery_errors() == Seq::<E>::empty(),
    ensures
        ({
            let forward = final(publication).placements();
            let reversed = final(publication).reversals();
            &&& forward.len() <= count
            &&& forall|i: int| 0 <= i < forward.len() ==> #[trigger] forward[i].0 == i
            &&& match result {
                Ok(()) => forward.len() == count && reversed.len() == 0
                    && (forall|i: int| 0 <= i < forward.len() ==> (#[trigger] forward[i]).1 == Ok::<(), E>(())),
                Err((error, recovery)) => recovery@ == final(publication).recovery_errors()
                    && reversed.len() == forward.len()
                    && (forall|i: int| 0 <= i < reversed.len() ==> #[trigger] reversed[i] == reversed.len() - 1 - i)
                    && (forall|i: int| 0 <= i < forward.len() - 1 ==> (#[trigger] forward[i]).1 == Ok::<(), E>(()))
                    && (forward.len() == 0 || forward.last().1 == Ok::<(), E>(())
                        || forward.last().1 == Err::<(), E>(error)),
            }
        }),
{
    let mut applied: Vec<(D, Option<D>)> = Vec::new();
    let mut index = 0;
    let failure;
    loop
        invariant_except_break
            publication.reversals().len() == 0,
            publication.recovery_errors() == Seq::<E>::empty(),
            index <= count,
            applied@.len() == index,
            publication.placements().len() == index,
            forall|i: int| 0 <= i < index ==> (#[trigger] publication.placements()[i]) == (i as usize, Ok::<(), E>(())),
        ensures
            publication.reversals().len() == 0,
            publication.recovery_errors() == Seq::<E>::empty(),
            applied@.len() == publication.placements().len(),
            applied@.len() <= count,
            forall|i: int| 0 <= i < publication.placements().len() ==> #[trigger] publication.placements()[i].0 == i,
            forall|i: int| 0 <= i < publication.placements().len() - 1
                ==> (#[trigger] publication.placements()[i]).1 == Ok::<(), E>(()),
            publication.placements().len() == 0 || publication.placements().last().1 == Ok::<(), E>(())
                || publication.placements().last().1 == Err::<(), E>(failure),
        decreases count - index,
    {
        if index == count { return Ok(()); }
        let (destination, present) = match publication.prepare(index) {
            Ok(prepared) => prepared,
            Err(error) => { failure = error; break; },
        };
        let backup = if present {
            match publication.save(index, &destination) {
                Ok(saved) => Some(saved),
                Err(error) => { failure = error; break; },
            }
        } else {
            None
        };
        let ghost before = publication.placements();
        assert(forall|i: int| 0 <= i < index ==> (#[trigger] before[i]) == (i as usize, Ok::<(), E>(())));
        let placed = publication.place(index, &destination);
        applied.push((destination, backup));
        match placed {
            Err(error) => { failure = error; break; },
            Ok(_unit) => {
                assert(placed == Ok::<(), E>(_unit));
                assert(_unit == ());
                assert forall|i: int| 0 <= i <= index
                    implies (#[trigger] publication.placements()[i]) == (i as usize, Ok::<(), E>(())) by {
                    if i < index {
                        assert(before[i] == (i as usize, Ok::<(), E>(())));
                        assert(publication.placements()[i] == before[i]);
                    } else {
                        assert(i as usize == index);
                        assert(publication.placements()[i] == (index, placed));
                        assert(placed == Ok::<(), E>(()));
                    }
                };
            },
        }
        index += 1;
    }

    let ghost forward = publication.placements();
    let ghost length = applied@.len();
    assert(length == forward.len() && length <= count);
    assert(forall|i: int| 0 <= i < forward.len() ==> #[trigger] forward[i].0 == i);
    assert(forall|i: int| 0 <= i < forward.len() - 1 ==> (#[trigger] forward[i]).1 == Ok::<(), E>(()));
    assert(forward.len() == 0 || forward.last().1 == Ok::<(), E>(()) || forward.last().1 == Err::<(), E>(failure));
    let mut recovery = Vec::new();
    while !applied.is_empty()
        invariant
            applied@.len() <= length,
            publication.placements() == forward,
            publication.reversals().len() == length - applied@.len(),
            recovery@ == publication.recovery_errors(),
            forall|i: int| 0 <= i < publication.reversals().len()
                ==> #[trigger] publication.reversals()[i] == length - 1 - i,
        decreases applied@.len(),
    {
        let index = applied.len() - 1;
        let (destination, backup) = applied.pop().unwrap();
        if let Err(error) = reverse_entry(publication, index, &destination, &backup) {
            recovery.push(error);
        }
    }
    Err((failure, recovery))
}

}

#[cfg(not(verus_keep_ghost))]
use super::{Result as NativeResult, asset_identity, member_path};
#[cfg(not(verus_keep_ghost))]
use std::{
    fs::{self, File},
    io::{self, ErrorKind},
    os::unix::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

#[cfg(not(verus_keep_ghost))]
const WORK: &str = ".chrono-harness/distribution-work";
#[cfg(not(verus_keep_ghost))]
const LOCK: &str = ".chrono-harness/.distribution-lock";
#[cfg(not(verus_keep_ghost))]
const PREPARED: &str = ".prepared";
#[cfg(not(verus_keep_ghost))]
const PUBLISHING: &str = ".publishing";

#[cfg(not(verus_keep_ghost))]
// verus-boundary 052ed1871335af9a4c9bc5c67ae35d3c5d3188d7a3703065d10a56af41b29499 Read device, inode and regular-file bits from Unix metadata for same_install_file.
fn same_file(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    asset_identity::same_install_file(
        left.is_file(),
        left.dev(),
        left.ino(),
        right.is_file(),
        right.dev(),
        right.ino(),
    )
}

#[cfg(not(verus_keep_ghost))]
pub(crate) struct Guard {
    area: PathBuf,
    gate: WriterLock,
    marker: PathBuf,
}

/// End the writer's lock at the operation boundary. A concurrent fork can
/// temporarily share this open file description until its exec closes it.
#[cfg(not(verus_keep_ghost))]
struct WriterLock(File);

#[cfg(not(verus_keep_ghost))]
// verus-boundary 62df54ef7f1b19bd2db106a10ec7c5c6d03b319e9f5e9d335cea4c083967ec78 Project File::try_lock and its OS errors into the observation shared by maintenance_writer and retain_stage_lease.
fn exclusive(file: File) -> asset_identity::StageLock<File, io::Error> {
    use asset_identity::StageLock;
    match file.try_lock() {
        Ok(()) => StageLock::Acquired(file),
        Err(fs::TryLockError::WouldBlock) => StageLock::Busy,
        Err(fs::TryLockError::Error(e)) => StageLock::Failed(e),
    }
}

#[cfg(not(verus_keep_ghost))]
impl Drop for WriterLock {
    // verus-boundary 9f085f69e37f3ebf75f403294e1ec1e27aaecc95c89505f3ad9a599b06cb8257 Unlock the gate's open file description when the Rust guard is dropped.
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[cfg(not(verus_keep_ghost))]
impl Guard {
    // verus-boundary 2e12bc78e8d6698f80b718ee2bbea9a64d9b556f3058ce5a2d11f4bf5665ccc1 Acquire the POSIX writer lock. Supply the link result and inode observations to claim_marker.
    pub(crate) fn acquire(root: &Path) -> NativeResult<Self> {
        let marker = member_path(root, LOCK)?;
        let area = member_path(root, WORK)?;
        fs::create_dir_all(&area).map_err(|e| e.to_string())?;
        let gate_path = member_path(&area, "gate")?;
        let gate = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&gate_path)
            .map_err(|e| e.to_string())?;
        gate.try_lock()
            .map_err(|e| format!("installation lock {}: {e}", marker.display()))?;
        let gate = WriterLock(gate);
        asset_identity::claim_marker(
            fs::hard_link(&gate_path, &marker).map_err(|e| {
                (
                    e.kind() == ErrorKind::AlreadyExists,
                    format!("installation lock {}: {e}", marker.display()),
                )
            }),
            || {
                let existing = fs::symlink_metadata(&marker).map_err(|e| e.to_string())?;
                Ok(same_file(
                    &gate.0.metadata().map_err(|e| e.to_string())?,
                    &existing,
                ))
            },
            || {
                format!(
                    "installation lock {}: existing owner unknown",
                    marker.display()
                )
            },
        )?;
        Ok(Self { area, gate, marker })
    }

    // verus-boundary 9b5ce5288f0ed723f7672d10183b8ec5677de3fbd1f701479b9f80fe2a34bd5a Create a private directory with tempfile, take a shared OS lease and link its ownership marker.
    pub(crate) fn stage(&self) -> NativeResult<Stage> {
        let temp = tempfile::Builder::new()
            .prefix("stage-")
            .rand_bytes(16)
            .tempdir_in(&self.area)
            .map_err(|e| e.to_string())?;
        let reader = File::open(temp.path()).map_err(|e| e.to_string())?;
        reader.lock_shared().map_err(|e| e.to_string())?;
        fs::hard_link(&self.marker, temp.path().join(PREPARED)).map_err(|e| e.to_string())?;
        Ok(Stage {
            path: temp.keep(),
            reader,
        })
    }
}

#[cfg(not(verus_keep_ghost))]
impl Drop for Guard {
    // verus-boundary 30daa008d62b80f69ffbcf134da7a5c62e3ad94cdac4bf137cd0b88e51882b3c Read gate and marker identities on RAII release. clear_marker permits unlink only for this gate.
    fn drop(&mut self) {
        let owned = self.gate.0.metadata().and_then(|gate| {
            fs::symlink_metadata(&self.marker).map(|marker| same_file(&gate, &marker))
        });
        let _ = asset_identity::clear_marker(owned, || fs::remove_file(&self.marker));
    }
}

#[cfg(not(verus_keep_ghost))]
pub(crate) struct Stage {
    path: PathBuf,
    reader: File,
}

#[cfg(not(verus_keep_ghost))]
impl Stage {
    // verus-boundary e1eb18bea50a052f63e52f9ebe3cb54a1d3bf89eefcbad661f11a5b3d412e09c Expose the borrowed native staging path without transferring its file lease.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    // verus-boundary b92f99c2e7d04468f2757522a607490edc292121f039adbcf2662210f2c6dad2 Clone the file descriptor and make the lease survive exec only in the requested child.
    pub(crate) fn borrow(&self, command: &mut Command) -> io::Result<()> {
        let lease = self.reader.try_clone()?;
        // Only this child receives the shared stage lease. Other stages can proceed on retry.
        unsafe {
            command.pre_exec(move || {
                rustix::io::fcntl_setfd(&lease, rustix::io::FdFlags::empty())
                    .map_err(io::Error::from)
            });
        }
        Ok(())
    }

    // verus-boundary 3183729dffd048fde960afcfd7542114d5f7a37a72cff1ec8c3264f390e021e3 Supply staged paths and open lease to run_transaction using the verified stage_steps.
    pub(crate) fn publish(self, root: &Path, entries: &[(PathBuf, String)]) -> NativeResult<()> {
        let owned = self.path.join(PREPARED);
        let publishing = self.path.join(PUBLISHING);
        let mut publisher = StagePublication {
            path: self.path,
            reader: Some(self.reader),
            owned,
            publishing,
            root,
            entries,
        };
        asset_identity::run_transaction(&asset_identity::stage_steps(), &mut publisher)?;
        Ok(())
    }
}

#[cfg(not(verus_keep_ghost))]
struct StagePublication<'a> {
    path: PathBuf,
    reader: Option<File>,
    owned: PathBuf,
    publishing: PathBuf,
    root: &'a Path,
    entries: &'a [(PathBuf, String)],
}

#[cfg(not(verus_keep_ghost))]
impl asset_identity::Transaction<asset_identity::StageStep, String> for StagePublication<'_> {
    // verus-boundary 8e7f694e00fe93fe3a33bcda9b30c013d06a9b0b99f199681f10d84883e182f8 Map each stage_steps operation to filesystem renames, native publication or lease release.
    fn apply(&mut self, step: asset_identity::StageStep) -> NativeResult<bool> {
        use asset_identity::StageStep;
        match step {
            StageStep::MarkPublishing => {
                fs::rename(&self.owned, &self.publishing).map_err(|e| e.to_string())?
            }
            StageStep::PublishEntries => super::publish(self.root, &self.path, self.entries)
                .map_err(|e| format!("{e}; recovery directory: {}", self.path.display()))?,
            StageStep::MarkPrepared => {
                fs::rename(&self.publishing, &self.owned).map_err(|e| e.to_string())?
            }
            StageStep::Release => {
                drop(self.reader.take());
                discard(
                    &self.path,
                    &self.path.parent().unwrap().join("gate"),
                    Duration::ZERO,
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(true)
    }
}

#[cfg(not(verus_keep_ghost))]
struct DirectoryEntries<'a> {
    items: fs::ReadDir,
    marker: &'a Path,
}

#[cfg(not(verus_keep_ghost))]
impl asset_identity::StageEntries<PathBuf, io::Error> for DirectoryEntries<'_> {
    // verus-boundary 9201308982bf59c3da96d48865a5d0783e3db65acd2b046272fc6ec6a15833d8 Supply one ReadDir item, marker identity, encoded name and native type result to entry_regular and cleanup_entry.
    fn next(&mut self) -> Option<io::Result<(PathBuf, asset_identity::CleanupEntry)>> {
        self.items.next().map(|item| {
            let item = item?;
            let path = item.path();
            let marker = path == self.marker;
            let name = item.file_name();
            let regular = asset_identity::entry_regular(marker, || {
                item.file_type().map(|kind| kind.is_file())
            })?;
            let action = asset_identity::cleanup_entry(marker, regular, name.as_encoded_bytes());
            Ok((path, action))
        })
    }
}

#[cfg(not(verus_keep_ghost))]
struct StageDiscard<'a> {
    path: &'a Path,
    gate: &'a Path,
    keep: Duration,
    owned: PathBuf,
    lease: Option<File>,
    files: Vec<PathBuf>,
}

#[cfg(not(verus_keep_ghost))]
impl asset_identity::Transaction<asset_identity::DiscardStep, io::Error> for StageDiscard<'_> {
    // verus-boundary c64c6d89f7df3df94cf5147a1ae96675660b96733de944ddeb636290f0b8383a Supply metadata, lock and marker observations to stage_directory, retain_stage_lease and stage_owner. Bind directory reads and native removals to inventory and remove_files.
    fn apply(&mut self, step: asset_identity::DiscardStep) -> io::Result<bool> {
        use asset_identity::DiscardStep;
        match step {
            DiscardStep::DirectoryAge => {
                let meta = fs::symlink_metadata(self.path)?;
                return asset_identity::stage_directory(meta.is_dir(), self.keep.as_secs(), || {
                    Ok(meta.modified()?.elapsed().ok().map(|age| age.as_secs()))
                });
            }
            DiscardStep::Lease => {
                let lease = File::open(self.path)?;
                return asset_identity::retain_stage_lease(&mut self.lease, exclusive(lease));
            }
            DiscardStep::Owner => {
                return asset_identity::stage_owner(
                    fs::symlink_metadata(&self.owned),
                    |e| e.kind() == ErrorKind::NotFound,
                    |marker| Ok(same_file(&fs::metadata(self.gate)?, &marker)),
                );
            }
            DiscardStep::Inventory => {
                let mut entries = DirectoryEntries {
                    items: fs::read_dir(self.path)?,
                    marker: &self.owned,
                };
                return asset_identity::inventory(&mut entries, &mut self.files);
            }
            DiscardStep::RemoveFiles => {
                return asset_identity::remove_files(&self.files, |file| fs::remove_file(file));
            }
            DiscardStep::RemoveMarker => fs::remove_file(&self.owned)?,
            DiscardStep::RemoveDirectory => fs::remove_dir(self.path)?,
        }
        Ok(true)
    }
}

#[cfg(not(verus_keep_ghost))]
// verus-boundary 71ec5b19b7074c097a8350348ce852d70490dc369526658f2c56aa4b36980e14 Bind filesystem metadata and a lease to run_transaction for the verified discard_steps.
fn discard(path: &Path, gate: &Path, keep: Duration) -> io::Result<bool> {
    let mut stage = StageDiscard {
        path,
        gate,
        keep,
        owned: path.join(PREPARED),
        lease: None,
        files: Vec::new(),
    };
    asset_identity::run_transaction(&asset_identity::discard_steps(), &mut stage)
}

#[cfg(not(verus_keep_ghost))]
// verus-boundary e8deeceb6ca8ba474a2053e84248ebc83583ed6a1e51aaa12262d02a684f6916 Supply the open file to maintenance_writer, entries to count_stage and inode observations to stage_owner and clear_marker.
pub(crate) fn maintain(root: &Path, seconds: u64) -> NativeResult<usize> {
    asset_identity::maintain_gate(
        seconds,
        "retention must be positive".to_owned(),
        || {
            let area = member_path(root, WORK)?;
            let gate = member_path(&area, "gate")?;
            asset_identity::maintenance_writer(
                File::open(&gate),
                |e| e.kind() == ErrorKind::NotFound,
                exclusive,
            )
            .map(|writer| writer.map(|file| (area, gate, WriterLock(file))))
            .map_err(|e| e.to_string())
        },
        |(area, gate, file)| {
            let removed =
                fs::read_dir(area)
                    .map_err(|e| e.to_string())?
                    .try_fold(0, |removed, entry| {
                        let entry = entry.map_err(|e| e.to_string())?;
                        asset_identity::count_stage(
                            removed,
                            entry.file_name().as_encoded_bytes(),
                            || "removed stage count overflow".to_owned(),
                            || {
                                discard(&entry.path(), &gate, Duration::from_secs(seconds))
                                    .map_err(|e| e.to_string())
                            },
                        )
                    })?;
            let marker = member_path(root, LOCK)?;
            let owned = asset_identity::stage_owner(
                fs::symlink_metadata(&marker),
                |e| e.kind() == ErrorKind::NotFound,
                |meta| Ok(same_file(&file.0.metadata()?, &meta)),
            );
            asset_identity::clear_marker(owned, || fs::remove_file(marker))
                .map_err(|e| e.to_string())?;
            Ok(removed)
        },
    )
}
