//! Distribution knows explicit release members and destinations, never host projects.
#![allow(unexpected_cfgs)]

#[cfg(not(verus_keep_ghost))]
pub mod asset_identity;
#[cfg(not(verus_keep_ghost))]
pub mod mise_install;
#[cfg(not(verus_keep_ghost))]
mod staging;

#[cfg(verus_keep_ghost)]
use super::{hex_digit, valid_hex};
#[cfg(not(verus_keep_ghost))]
use asset_identity::valid_hex;
#[cfg(not(verus_keep_ghost))]
use verus_builtin_macros::verus;
#[cfg(verus_keep_ghost)]
use vstd::{prelude::*, string::StringSliceAdditionalSpecFns};

verus! {
/// Admission of a decoded release header before validating its platform members.
pub fn valid_release_header(schema: &[u8], commit: &[u8], tree: &[u8], platform_count: usize)
    -> (valid: bool)
    ensures valid == (
        schema@ == "chrono-release/v1".spec_bytes() && platform_count > 0
        && commit.len() == 40
        && (forall|i: int| 0 <= i < commit.len() ==> hex_digit(#[trigger] commit[i]))
        && tree.len() == 40
        && (forall|i: int| 0 <= i < tree.len() ==> hex_digit(#[trigger] tree[i]))
    ),
{
    let expected = "chrono-release/v1".as_bytes();
    if schema.len() != expected.len() { return false; }
    let mut i = 0;
    while i < expected.len()
        invariant i <= expected.len(), schema.len() == expected.len(),
            expected@ == "chrono-release/v1".spec_bytes(),
            forall|j: int| 0 <= j < i ==> schema[j] == #[trigger] expected[j],
        decreases expected.len() - i,
    {
        if schema[i] != expected[i] { return false; }
        i += 1;
    }
    assert(schema@ =~= expected@);
    valid_hex(commit, 40) && valid_hex(tree, 40) && platform_count > 0
}
}

#[cfg(not(verus_keep_ghost))]
pub use native::*;
#[cfg(not(verus_keep_ghost))]
use native::{Result, member_path, publish};

#[cfg(not(verus_keep_ghost))]
mod native {
    use super::{asset_identity, staging, valid_release_header};
    use serde::{Deserialize, Serialize, de::DeserializeOwned};
    use serde_json::{Value, json as value};
    use serde_with::{MapPreventDuplicates, serde_as};
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;
    use std::{
        collections::{BTreeMap, BTreeSet},
        fs, io,
        path::{Component, Path, PathBuf},
        process::Command,
    };

    pub(super) type Result<T> = std::result::Result<T, String>;

    const LOCK_PATH: &str = ".chrono-harness/distribution.json";
    const BOOTSTRAP_PATH: &str = ".chrono-harness/install.sh";

    #[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(deny_unknown_fields)]
    pub struct Asset {
        pub file: String,
        pub sha256: String,
        pub size: u64,
    }
    impl Asset {
        // verus-boundary 6f2c9551c29dee7472e40248ff333b97cd04c7c37760e4eeb5c7707be96b6a9a Borrow the file, digest and size from one deserialized Asset for admit_install_platform.
        fn installer_identity(&self) -> asset_identity::InstallerIdentity<'_> {
            asset_identity::InstallerIdentity {
                file: &self.file,
                digest: &self.sha256,
                size: self.size,
            }
        }
    }
    #[serde_as]
    #[derive(Clone, Debug, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Release {
        pub schema: String,
        pub version: String,
        pub source_commit: String,
        pub source_tree: String,
        #[serde_as(deserialize_as = "MapPreventDuplicates<_, MapPreventDuplicates<_, _>>")]
        pub platforms: BTreeMap<String, BTreeMap<String, Asset>>,
    }
    impl Release {
        // verus-boundary e9a0f1c6de47b9e38b4f67b03967f404b3c96b49b2bcac6b72d80ddc7ce833cf Borrow the manifest version and both Git object IDs for admit_assembly_source.
        fn assembly_source(&self) -> asset_identity::AssemblySource<'_> {
            asset_identity::AssemblySource {
                version: &self.version,
                commit: &self.source_commit,
                tree: &self.source_tree,
            }
        }
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    #[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
    pub enum Source {
        Https { base_url: String, curl: String },
        Directory { path: PathBuf },
    }
    #[serde_as]
    #[derive(Clone, Debug, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Lock {
        pub schema: String,
        pub version: String,
        pub source: Source,
        pub manifest: Asset,
        #[serde_as(deserialize_as = "MapPreventDuplicates<_, _>")]
        pub installers: BTreeMap<String, Asset>,
        #[serde_as(deserialize_as = "MapPreventDuplicates<_, _>")]
        pub install: BTreeMap<String, String>,
    }
    #[serde_as]
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Plan {
        schema: String,
        version: String,
        #[serde_as(deserialize_as = "MapPreventDuplicates<_, _>")]
        assets: BTreeMap<String, String>,
    }

    // verus-boundary 28a62af6a7542feb7f8ef894605500e5d8047a53c7fab8510a08f1a121be6aca Read a file through BufReader and deserialize the requested wire type using serde_json.
    fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
        let file = fs::File::open(path).map_err(|error| error.to_string())?;
        serde_json::from_reader(io::BufReader::new(file)).map_err(|error| error.to_string())
    }
    // verus-boundary 8a539a73890a1b457b8855ea3727112b755a4710e809144fbc9caa71f1bd903a Serialize the manifest as newline-terminated pretty JSON and write those bytes to the requested file.
    fn write<T: Serialize>(path: &Path, data: &T) -> Result<()> {
        let mut bytes = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        fs::write(path, bytes).map_err(|e| e.to_string())
    }
    // verus-boundary ae7b634ade0ab5790edecf6c19fa8dc81392347b32539d7c9e5ad22f00f1fe52 Format the offending input with Rust debug escaping after declared_name rejects it.
    fn name(s: &str) -> Result<()> {
        asset_identity::declared_name(s.as_bytes()).map_err(|reason| format!("{reason}: {s:?}"))
    }
    // verus-boundary 5da5213b8fc46d02a258f755af70a1b2f57ee71214ca9d63089aa7bf5e5c3198 Borrow declaration bytes from the serde record and format the error selected by admit_asset.
    fn asset(a: &Asset) -> Result<()> {
        asset_identity::admit_asset(a.file.as_bytes(), a.sha256.as_bytes(), a.size).map_err(
            |error| match error {
                asset_identity::AssetFault::Name => format!("invalid release name: {:?}", a.file),
                asset_identity::AssetFault::Identity => "invalid asset digest/size".to_owned(),
            },
        )
    }
    // verus-boundary 6374bb21dd6179ee4f114aec536e239335e4d42467da3efb221d7aaa88029928 Read metadata from the filesystem and attach the path to the error selected by regular_file.
    fn require_regular_file(path: &Path) -> Result<()> {
        let meta = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        asset_identity::regular_file(meta.is_file())
            .map_err(|reason| format!("{reason}: {}", path.display()))
    }

    // verus-boundary c1c35eb2938d7ef9ec6f08dbe3d133a145bd86ed03f151c79d98343190216f9f Check both metadata observations with regular_file, then stream through the SHA-256 library and report the actual byte count.
    pub(super) fn file_identity(path: &Path) -> Result<(String, u64)> {
        require_regular_file(path)?;
        let mut file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        asset_identity::regular_file(file.metadata().map_err(|e| e.to_string())?.is_file())
            .map_err(|reason| format!("{reason}: {}", path.display()))?;
        let mut digest = digest_io::IoWrapper(Sha256::new());
        let size = io::copy(&mut file, &mut digest).map_err(|e| e.to_string())?;
        Ok((hex::encode(digest.0.finalize()), size))
    }

    struct MemberComponents<'a> {
        parts: std::path::Components<'a>,
        path: PathBuf,
    }

    impl asset_identity::MemberSource<io::Error> for MemberComponents<'_> {
        // verus-boundary 0c86fe584477f5269408e12311b5c8c5f77819483db4ae15a23aa8576fe41d07 Expose the next std::path component and symlink_metadata outcome to check_member.
        fn next(&mut self) -> Option<asset_identity::Observation<io::Error>> {
            use asset_identity::Observation;
            let Component::Normal(part) = self.parts.next()? else {
                return Some(Observation::InvalidComponent);
            };
            self.path.push(part);
            Some(match fs::symlink_metadata(&self.path) {
                Ok(metadata) if metadata.is_symlink() => Observation::Symlink,
                Ok(_) => Observation::Present,
                Err(error) if error.kind() == io::ErrorKind::NotFound => Observation::Missing,
                Err(error) => Observation::Io(error),
            })
        }
    }

    // verus-boundary bf162647c6900d704c98aa52eb3460f9a45d28114197de1de8bc011af981c64b Feed OS path components to check_member and render the selected path error using the observed path.
    pub(super) fn member_path(root: &Path, member: &str) -> Result<PathBuf> {
        use asset_identity::MemberError;
        let mut source = MemberComponents {
            parts: Path::new(member).components(),
            path: root.to_path_buf(),
        };
        match asset_identity::check_member(member.as_bytes(), &mut source) {
            Ok(()) => Ok(source.path),
            Err(MemberError::InvalidPath) => Err(format!("invalid relative path: {member:?}")),
            Err(MemberError::Symlink) => Err(format!(
                "symlink path is not allowed: {}",
                source.path.display()
            )),
            Err(MemberError::Io(error)) => Err(format!("{}: {error}", source.path.display())),
        }
    }

    // verus-boundary ebde6ad9794438e8e3f40486c32451e66034a54b8daa8c3a2880b99676a9e558 Measure the opened file and encode the result as an Asset validated by admit_asset.
    fn inspect(path: &Path, file: String) -> Result<Asset> {
        let (sha256, size) = file_identity(path)?;
        let a = Asset { file, sha256, size };
        asset(&a)?;
        Ok(a)
    }
    // verus-boundary 399ff222323be93e361a1ff7e72b452bc58ced70dabcc1a14ad8513c1c2daccb Pass the measured digest and length to checked_identity and attach the manifest filename to its error.
    fn verify(path: &Path, a: &Asset) -> Result<()> {
        asset(a)?;
        let (digest, size) = file_identity(path)?;
        asset_identity::checked_identity(&a.sha256, a.size, &digest, size)
            .map_err(|reason| format!("{reason}: {}", a.file))
    }
    // verus-boundary 9868ed19acd38f66f71e35181be29f81eed96b0d566681c2efc4077e67518b06 Read the target OS and architecture from Rust's compile-time platform constants.
    pub fn platform() -> String {
        format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
    }
    // verus-boundary 13c49b2e4b2ef0015ac7c792818ebb9147adf3ead27abc30b9cb7b48e9e88e8c Traverse the serde platform maps and supply their ordered keys and insertion results to valid_release_header, check_members and available_asset.
    fn release(r: &Release) -> Result<()> {
        asset_identity::require(
            valid_release_header(
                r.schema.as_bytes(),
                r.source_commit.as_bytes(),
                r.source_tree.as_bytes(),
                r.platforms.len(),
            ),
            || "invalid release identity".to_owned(),
        )?;
        name(&r.version)?;
        let mut files = BTreeSet::new();
        let mut members: Option<Vec<&String>> = None;
        let installer = asset_identity::installer_name().to_owned();
        for (p, tools) in &r.platforms {
            name(p)?;
            members = Some(asset_identity::check_members(
                asset_identity::platform_available(tools, &installer),
                members,
                tools.keys().collect(),
            )?);
            for (n, a) in tools {
                name(n)?;
                asset(a)?;
                asset_identity::require(
                    asset_identity::available_asset(
                        &a.file,
                        &format!("{n}-{p}"),
                        files.insert(&a.file),
                    ),
                    || "ambiguous release asset".to_owned(),
                )?;
            }
        }
        Ok(())
    }
    // verus-boundary c244b8aae44875cf1d5faa468d4e255cd8913f69403d4c88657df538e1a23d32 Observe the filesystem directory type or parse HTTPS input and report the directory_source or https_source decision.
    fn source(s: &Source) -> Result<()> {
        let valid = match s {
            Source::Directory { path } => {
                asset_identity::directory_source(path.is_absolute(), path.is_dir())
            }
            Source::Https { base_url, curl } => asset_identity::https_source(
                base_url.strip_prefix("https://").map(str::as_bytes),
                curl,
            ),
        };
        asset_identity::require(valid, || {
            "source must be an absolute directory or HTTPS base URL with explicit curl".to_owned()
        })
    }
    // verus-boundary eca944773df6f7e92c6e18534f13794273f28244e95feddaaafa13ed2cfd91c3 Decode the lock maps and format errors from install_declaration, destination and the installer filename comparison.
    fn lock(l: &Lock) -> Result<()> {
        asset_identity::require(
            asset_identity::install_declaration(&l.schema, l.install.len(), l.installers.len()),
            || "invalid install declaration".to_owned(),
        )?;
        name(&l.version)?;
        asset(&l.manifest)?;
        source(&l.source)?;
        let mut destinations = BTreeSet::new();
        for (n, dst) in &l.install {
            name(n)?;
            use asset_identity::Destination;
            match asset_identity::destination(dst.as_bytes(), destinations.insert(dst)) {
                Destination::Accepted => (),
                Destination::Prefix => {
                    return Err("tools must install under .chrono-harness/bin/".into());
                }
                Destination::Name => {
                    return Err(format!(
                        "invalid release name: {:?}",
                        &dst[".chrono-harness/bin/".len()..]
                    ));
                }
                Destination::Duplicate => return Err("duplicate install destination".into()),
            }
        }
        for (p, a) in &l.installers {
            name(p)?;
            asset(a)?;
            asset_identity::require(
                asset_identity::same_text(&a.file, &format!("chrono-distribution-{p}")),
                || "installer platform mismatch".to_owned(),
            )?;
        }
        Ok(())
    }
    // verus-boundary 176926d15a6595447c7c1e8fa0070e301ab939c61588c234d6a890c9a8ff5839 Borrow the staging lease and wire curl to download_attempts, which controls the retry count and terminal outcome.
    fn download(
        curl: &str,
        url: &str,
        destination: &Path,
        stage: Option<&staging::Stage>,
    ) -> Result<()> {
        struct Curl<'a> {
            curl: &'a str,
            url: &'a str,
            destination: &'a Path,
            stage: Option<&'a staging::Stage>,
        }
        impl asset_identity::Transport<String> for Curl<'_> {
            // verus-boundary 91a5dca3bcaefe712974793769dacf1a0321a0d0a354969826e3dcc037a0ac14 Run one curl process, refresh its URL on request and report the original exit and HTTP status to download_attempts.
            fn request(
                &mut self,
                attempt: u8,
                refresh: bool,
            ) -> std::result::Result<(), (String, i32, String)> {
                let Self {
                    curl,
                    url,
                    destination,
                    stage,
                } = *self;
                let local_error = |error: String| (error, -1, String::new());
                let mut selected = url.to_owned();
                if refresh {
                    let nonce = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_err(|e| local_error(e.to_string()))?
                        .as_nanos();
                    let separator = if url.contains('?') { '&' } else { '?' };
                    selected = format!(
                        "{url}{separator}chrono_refresh={nonce}-{}-{}",
                        std::process::id(),
                        attempt - 1
                    );
                }
                let mut command = Command::new(curl);
                if let Some(stage) = stage {
                    stage
                        .borrow(&mut command)
                        .map_err(|e| local_error(e.to_string()))?;
                }
                command
                    .args([
                        "--disable",
                        "--fail",
                        "--location",
                        "--silent",
                        "--show-error",
                        "--proto",
                        "=https",
                        "--proto-redir",
                        "=https",
                        "--connect-timeout",
                        "30",
                        "--max-time",
                        "300",
                        "--output",
                    ])
                    .arg(destination);
                if refresh {
                    command.args(["--header", "Cache-Control: no-cache"]);
                }
                let result = command
                    .args(["--write-out", "%{response_code}", "--url", &selected])
                    .output()
                    .map_err(|e| local_error(format!("download: {e}")))?;
                let code = String::from_utf8_lossy(&result.stdout);
                if result.status.success() {
                    return Ok(());
                }
                Err((
                    format!("download failed: HTTP {code} ({})", result.status),
                    result.status.code().unwrap_or(-1),
                    code.trim().to_owned(),
                ))
            }
        }
        asset_identity::download_attempts(&mut Curl {
            curl,
            url,
            destination,
            stage,
        })
    }
    // verus-boundary 28405e9db97d43bed8f2bd5dad68863aac014ff19bfdd3afb7b8b7ee160a5ea2 Read the declared document or measured SHA-256 for expectation and atomically persist the verified tempfile.
    fn fetch_release(
        repository: &str,
        tag: &str,
        filename: &str,
        dest: &Path,
        curl: &str,
        sha256: Option<&str>,
        expected_json: Option<&str>,
    ) -> Result<Value> {
        let (owner, project) = repository
            .split_once('/')
            .ok_or("expected owner/repository")?;
        for part in [owner, project, tag, filename] {
            name(part)?;
        }
        use asset_identity::Expected;
        let expected = asset_identity::expectation(sha256, expected_json)
            .ok_or("supply exactly one expected SHA-256 or JSON document")?;
        let expected = match expected {
            Expected::Hash(hash) => Expected::Hash(hash),
            Expected::Document(path) => Expected::Document(read::<Value>(Path::new(path))?),
        };
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let stage = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        let url = format!("https://github.com/{repository}/releases/download/{tag}/{filename}");
        download(curl, &url, stage.path(), None)?;
        let (observed, size) = file_identity(stage.path())?;
        match expected {
            Expected::Hash(hash) => {
                asset_identity::require(asset_identity::same_text(&observed, hash), || {
                    format!("SHA-256 mismatch for {filename}")
                })?
            }
            Expected::Document(document) => {
                asset_identity::require(read::<Value>(stage.path())? == document, || {
                    format!("JSON identity mismatch for {filename}")
                })?
            }
        }
        stage.persist(dest).map_err(|e| e.to_string())?;
        Ok(value!({"asset":filename,"size":size,"sha256":observed}))
    }
    #[derive(Deserialize)]
    struct PublishedRelease {
        id: u64,
        draft: bool,
        tag_name: String,
    }

    #[derive(Deserialize)]
    struct PublishedAsset {
        id: u64,
        name: String,
        state: String,
        size: u64,
        digest: Option<String>,
    }

    // verus-boundary 2a62e8d0dd525dc16bee7cd442d2be9a93eaf2285e2add853b69653fef852de4 Call GitHub's REST interface and deserialize its stdout after require checks the exit status.
    fn github_json<T: DeserializeOwned>(args: &[&str]) -> Result<T> {
        let output = Command::new("gh")
            .args(["api", "--hostname", "github.com"])
            .args(args)
            .output()
            .map_err(|e| format!("GitHub release metadata: {e}"))?;
        asset_identity::require(output.status.success(), || {
            format!(
                "GitHub release metadata: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )
        })?;
        serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())
    }

    struct PublishedFetch<'a> {
        endpoint: String,
        stage: &'a tempfile::NamedTempFile,
        asset: &'a PublishedAsset,
        verifier: &'a [String],
        identity: Option<(String, u64)>,
    }

    impl asset_identity::Transaction<asset_identity::FetchStep, String> for PublishedFetch<'_> {
        // verus-boundary b8d11b7902fceff3f148b5d978fec46896371fff2e201d9278b7c9c55a3e9fdf Execute the gh transfer, measure published_bytes and run the requested external verifier in validate_fetch order.
        fn apply(&mut self, step: asset_identity::FetchStep) -> Result<bool> {
            use asset_identity::FetchStep;
            match step {
                FetchStep::Acquire => {
                    let out = self.stage.reopen().map_err(|e| e.to_string())?;
                    let status = Command::new("gh")
                        .args([
                            "api",
                            "--hostname",
                            "github.com",
                            "-H",
                            "Accept: application/octet-stream",
                            "--allow-escape-sequences",
                            &self.endpoint,
                        ])
                        .stdout(out)
                        .status()
                        .map_err(|e| format!("asset download: {e}"))?;
                    asset_identity::require(status.success(), || {
                        format!("asset download: {status}")
                    })?;
                }
                FetchStep::VerifyTransport => {
                    let (hash, size) = file_identity(self.stage.path())?;
                    let declared = self
                        .asset
                        .digest
                        .as_deref()
                        .map(|digest| {
                            digest
                                .strip_prefix("sha256:")
                                .ok_or("unsupported asset digest")
                        })
                        .transpose()?;
                    asset_identity::require(
                        asset_identity::published_bytes(size, self.asset.size, declared, &hash),
                        || format!("release asset identity mismatch for {}", self.asset.name),
                    )?;
                    self.identity = Some((hash, size));
                }
                FetchStep::VerifyContents => {
                    let (program, args) = self
                        .verifier
                        .split_first()
                        .ok_or("missing verifier command")?;
                    let output = Command::new(program)
                        .args(args)
                        .arg(self.stage.path())
                        .output()
                        .map_err(|e| format!("asset verifier: {e}"))?;
                    asset_identity::require(output.status.success(), || {
                        format!(
                            "asset verifier ({}): {}",
                            output.status,
                            String::from_utf8_lossy(&output.stderr).trim()
                        )
                    })?;
                }
            }
            Ok(true)
        }
    }

    // verus-boundary 51af4dabb2ce9920786a61ab593b22f16bb9877258ca36d7f6375b40dd7b7aae Read GitHub release and paginated asset records for published_tag, unique_upload and validate_fetch, then persist the verified tempfile.
    fn fetch_published(
        repository: &str,
        tag: &str,
        filename: &str,
        dest: &Path,
        verifier: &[String],
    ) -> Result<Value> {
        asset_identity::require(!(verifier.is_empty()), || {
            "supply -- VERIFIER [ARGS...]".to_owned()
        })?;
        let (owner, project) = repository
            .split_once('/')
            .ok_or("expected owner/repository")?;
        for part in [owner, project, tag, filename] {
            name(part)?;
        }
        let releases = format!("repos/{repository}/releases");
        let release: PublishedRelease = github_json(&[&format!("{releases}/tags/{tag}")])?;
        asset_identity::require(
            asset_identity::published_tag(release.draft, &release.tag_name, tag),
            || format!("no published release for tag {tag}"),
        )?;
        let pages: Vec<Vec<PublishedAsset>> = github_json(&[
            "--paginate",
            "--slurp",
            &format!("{releases}/{}/assets?per_page=100", release.id),
        ])?;
        let mut matches = pages
            .into_iter()
            .flatten()
            .filter(|asset| asset.name == filename);
        let asset = matches
            .next()
            .ok_or_else(|| format!("missing release asset {filename}"))?;
        asset_identity::require(
            asset_identity::unique_upload(matches.next().is_some(), &asset.state),
            || format!("ambiguous or incomplete release asset {filename}"),
        )?;
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let stage = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        let mut fetch = PublishedFetch {
            endpoint: format!("{releases}/assets/{}", asset.id),
            stage: &stage,
            asset: &asset,
            verifier,
            identity: None,
        };
        asset_identity::require(asset_identity::validate_fetch(&mut fetch)?, || {
            "asset validation declined".to_owned()
        })?;
        let (hash, size) = fetch.identity.ok_or("missing verified asset identity")?;
        stage.persist(dest).map_err(|e| e.to_string())?;
        Ok(value!({"asset":filename,"size":size,"sha256":hash}))
    }

    // verus-boundary 144013bc18c862d0d6c361efbd341f0b3456d03cf5c173f3df80154bff8fdb7e Adapt the selected local path or HTTPS transport to a staged file, measured by verify.
    fn fetch(s: &Source, a: &Asset, to: &Path, stage: &staging::Stage) -> Result<()> {
        asset(a)?;
        source(s)?;
        match s {
            Source::Directory { path } => {
                let from = member_path(path, &a.file)?;
                fs::copy(from, to).map_err(|e| e.to_string())?;
            }
            Source::Https { base_url, curl } => {
                let url = format!("{}/{}", base_url.trim_end_matches('/'), a.file);
                download(curl, &url, to, Some(stage))?;
            }
        }
        verify(to, a)
    }
    // verus-boundary 8926d94087de2d340b1e35ef2a7237a56173830de882a397435d82c63b63451b Run the requested Git operation and decode its streams after require checks the exit status.
    fn git(root: &Path, args: &[&str]) -> Result<String> {
        let out = Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .map_err(|e| e.to_string())?;
        asset_identity::require(out.status.success(), || {
            String::from_utf8_lossy(&out.stderr).into_owned()
        })?;
        String::from_utf8(out.stdout)
            .map(|s| s.trim().into())
            .map_err(|e| e.to_string())
    }
    struct PackagePublication<'a> {
        root: &'a Path,
        commit: &'a str,
        stage: &'a Path,
        output: &'a Path,
    }

    impl asset_identity::Transaction<asset_identity::PackageStep, String> for PackagePublication<'_> {
        // verus-boundary f9e531b26731be32eb31934d77794bb1891b8acca6008f9bc8d46fac63d95eb1 Obtain Git cleanliness and HEAD observations or rename the staged package in the order enforced by run_transaction.
        fn apply(&mut self, step: asset_identity::PackageStep) -> Result<bool> {
            use asset_identity::PackageStep;
            match step {
                PackageStep::Clean => Ok(asset_identity::clean_source(&git(
                    self.root,
                    &["status", "--porcelain"],
                )?)),
                PackageStep::Commit => Ok(asset_identity::same_text(
                    &git(self.root, &["rev-parse", "HEAD"])?,
                    self.commit,
                )),
                PackageStep::Rename => fs::rename(self.stage, self.output)
                    .map(|()| true)
                    .map_err(|e| e.to_string()),
            }
        }
    }

    /// Package only the plan's already built files from a clean, fixed source tree.
    /// Build provenance/SDK closure is a separate obligation; SHA-256 is byte identity.
    // verus-boundary c5f3a7aa88437cee9c435c0d39ceb6b474a784d48da77c8cd68e25439020fb08 Read Git identifiers, executable modes and manifest paths, copy assets and provide the final Git observations to package_steps.
    fn pack(root: &Path, assets: &Path, plan: &Path, out: &Path) -> Result<Value> {
        let plan: Plan = read(plan)?;
        asset_identity::require(
            asset_identity::pack_plan(&plan.schema, plan.assets.len()),
            || "invalid release plan".to_owned(),
        )?;
        name(&plan.version)?;
        asset_identity::require(
            asset_identity::clean_source(&git(root, &["status", "--porcelain"])?),
            || "release source tree is dirty".to_owned(),
        )?;
        let commit = git(root, &["rev-parse", "HEAD"])?;
        let tree = git(root, &["rev-parse", "HEAD^{tree}"])?;
        asset_identity::require(asset_identity::absent_output(1, out.exists()), || {
            "release output already exists".to_owned()
        })?;
        let parent = out.parent().ok_or("output has no parent")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let stage = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
        let p = platform();
        let mut tools = BTreeMap::new();
        for (n, path) in plan.assets {
            name(&n)?;
            let from = member_path(assets, &path)?;
            let mode = fs::metadata(&from)
                .map_err(|e| e.to_string())?
                .permissions()
                .mode();
            asset_identity::require(staging::reuse_payload(Some(mode)), || {
                format!("not executable: {path}")
            })?;
            let file = format!("{n}-{p}");
            fs::copy(from, stage.path().join(&file)).map_err(|e| e.to_string())?;
            tools.insert(n, inspect(&stage.path().join(&file), file)?);
        }
        let r = Release {
            schema: "chrono-release/v1".into(),
            version: plan.version,
            source_commit: commit,
            source_tree: tree,
            platforms: BTreeMap::from([(p.clone(), tools)]),
        };
        release(&r)?;
        write(&stage.path().join("release.json"), &r)?;
        let mut publication = PackagePublication {
            root,
            commit: &r.source_commit,
            stage: stage.path(),
            output: out,
        };
        asset_identity::require(
            asset_identity::run_transaction(&asset_identity::package_steps(), &mut publication)?,
            || "release source changed while packaging".to_owned(),
        )?;
        Ok(
            value!({"platform":p,"version":r.version,"source_commit":r.source_commit,"source_tree":r.source_tree}),
        )
    }
    /// Combine explicitly supplied, matching platform packages; no directory discovery.
    // verus-boundary f1468f9a6a823283ff3f00b7d5d9d2249a03ffe036719baa2dbece56799eb478 Read and copy platform packages admitted by admit_assembly_source and platform_available before publish_assembly.
    fn assemble(
        inputs: &[PathBuf],
        out: &Path,
        origin: Source,
        promotion: Option<(&String, &String)>,
    ) -> Result<Value> {
        source(&origin)?;
        if let Some((from, to)) = promotion {
            name(from)?;
            name(to)?;
            asset_identity::require(!(asset_identity::same_text(from, to)), || {
                "promotion needs different input and output versions".to_owned()
            })?;
        }
        asset_identity::require(
            asset_identity::absent_output(inputs.len(), out.exists()),
            || "need inputs and absent output".to_owned(),
        )?;
        let parent = out.parent().ok_or("output has no parent")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let stage = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
        let mut combined: Option<Release> = None;
        for dir in inputs {
            let r: Release = read(&dir.join("release.json"))?;
            release(&r)?;
            asset_identity::admit_assembly_source(
                promotion.map(|(from, _)| from),
                combined.as_ref().map(Release::assembly_source),
                r.assembly_source(),
            )
            .map_err(|error| match error {
                asset_identity::AssemblyError::PromotionVersion => {
                    "promotion input version differs"
                }
                asset_identity::AssemblyError::DifferentSource => {
                    "platform source/version mismatch"
                }
            })?;
            let c = combined.get_or_insert_with(|| Release {
                schema: r.schema.clone(),
                version: r.version.clone(),
                source_commit: r.source_commit.clone(),
                source_tree: r.source_tree.clone(),
                platforms: BTreeMap::new(),
            });
            for (p, members) in r.platforms {
                asset_identity::require(
                    asset_identity::platform_available(&c.platforms, &p),
                    || format!("duplicate platform: {p}"),
                )?;
                for a in members.values() {
                    let from = member_path(dir, &a.file)?;
                    require_regular_file(&from)?;
                    let staged = stage.path().join(&a.file);
                    fs::copy(from, &staged).map_err(|e| e.to_string())?;
                    verify(&staged, a)?;
                }
                c.platforms.insert(p, members);
            }
        }
        let mut r = combined.unwrap();
        if let Some((_, version)) = promotion {
            r.version = version.into();
        }
        release(&r)?;
        let mut output = AssemblyPublication {
            release: &r,
            stage: stage.path(),
            destination: out,
            origin,
        };
        let (identity, bootstrap) = asset_identity::publish_assembly(&mut output)?;
        Ok(
            value!({"manifest":identity,"bootstrap":bootstrap,"version":r.version,"platforms":r.platforms.keys().collect::<Vec<_>>()}),
        )
    }

    struct AssemblyPublication<'a> {
        release: &'a Release,
        stage: &'a Path,
        destination: &'a Path,
        origin: Source,
    }

    impl asset_identity::Publication<Asset, String> for AssemblyPublication<'_> {
        // verus-boundary af6dff08a71f95fcdf995dc100aa5e53989a2751262117b7c8fccd0a0a3d0db4 Serialize release.json and measure the file written for publish_assembly.
        fn manifest(&mut self) -> Result<Asset> {
            let path = self.stage.join("release.json");
            write(&path, self.release)?;
            inspect(&path, "release.json".into())
        }

        // verus-boundary 53e67df853d4cfa803904caa30cb083140b4843e1ea5b8504c6827bb85ed1a3f Read platform object sections for native_release_protocol and write the shell installer in publish_assembly.
        fn launcher(&mut self) -> Result<Asset> {
            let members = self
                .release
                .platforms
                .values()
                .next()
                .unwrap()
                .keys()
                .cloned()
                .collect::<Vec<_>>();
            let lock = adoption(
                &self.stage.join("release.json"),
                self.release,
                self.origin.clone(),
                &members,
            )?;
            use object::{Object, ObjectSection};
            let mut native = BTreeSet::new();
            for (platform, installer) in &lock.installers {
                let image =
                    fs::File::open(self.stage.join(&installer.file)).map_err(|e| e.to_string())?;
                let cache = object::read::ReadCache::new(image);
                let Ok(file) = object::File::parse(&cache) else {
                    continue;
                };
                let section = file
                    .section_by_name(".chrono_launch")
                    .or_else(|| file.section_by_name("__chrono_launch"));
                if section
                    .and_then(|s| s.data().ok())
                    .is_some_and(asset_identity::native_release_protocol)
                {
                    native.insert(platform.clone());
                }
            }
            let path = self.stage.join("install.sh");
            launcher(&path, &lock, None, &native)?;
            inspect(&path, "install.sh".into())
        }

        // verus-boundary 3dd1085e4b8bfd50725a57049b849811a8d927c7ef07e068005659711f47246a Rename the staged release directory at the publish_assembly commit step.
        fn rename(&mut self) -> Result<()> {
            fs::rename(self.stage, self.destination).map_err(|e| e.to_string())
        }
    }

    struct InstallPublication<'a> {
        root: &'a Path,
        stage: &'a Path,
        entries: &'a [(PathBuf, String)],
    }

    impl staging::InstallPublication<PathBuf, String> for InstallPublication<'_> {
        // verus-boundary 3a758b58e867132d2b33fc0fdc2ab93d261aa5cbc081c78a9d01e2d08aac4491 Supply path observations and parent creation to prepare_destination before publish_install decides whether to save a backup.
        fn prepare(&mut self, index: usize) -> Result<(PathBuf, bool)> {
            let relative = &self.entries[index].1;
            let to = member_path(self.root, relative)?;
            let present = asset_identity::prepare_destination(
                to.exists(),
                || to.is_file(),
                || format!("destination is not a file: {relative}"),
                || {
                    fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
                    Ok(to.exists())
                },
            )?;
            Ok((to, present))
        }

        // verus-boundary 4552ccd50a2ef189ca09a721918c0fc87cff59e04c7ceacbcee893993d7e5ee0 Rename the existing destination into the backup slot indexed by publish_install.
        fn save(&mut self, index: usize, to: &PathBuf) -> Result<PathBuf> {
            let saved = self.stage.join(format!("backup-{index}"));
            fs::rename(to, &saved).map_err(|e| e.to_string())?;
            Ok(saved)
        }

        // verus-boundary 954a4eb98bcdb6a9285a87c92fcadae6e940ae637c83ce3c2bc0541de6246f92 Perform the requested filesystem rename from the staged entry to its checked destination.
        fn place(&mut self, index: usize, to: &PathBuf) -> Result<()> {
            fs::rename(&self.entries[index].0, to).map_err(|e| e.to_string())
        }

        // verus-boundary 0789e2531fcf1b483a722479d9ac02de585315e0c769e6d4cefd83913e2fc64a Supply the observed path presence and remove_file result to unlink_if during reverse_entry.
        fn clear(&mut self, _: usize, to: &PathBuf) -> Result<()> {
            asset_identity::unlink_if(Ok(to.exists()), || {
                fs::remove_file(to).map_err(|e| format!("{}: {e}", to.display()))
            })
        }

        // verus-boundary 33a9145059502ba93b7d541fb33f652c3be3d9736c2a08b649b3debf395ce06a Restore a saved path by rename, including both paths in any restoration error.
        fn restore(&mut self, _: usize, saved: &PathBuf, to: &PathBuf) -> Result<()> {
            fs::rename(saved, to)
                .map_err(|e| format!("{} -> {}: {e}", saved.display(), to.display()))
        }
    }

    /// Roll back ordinary rename failures, retaining backups if recovery itself fails.
    /// This does not promise crash atomicity or cooperation from unrelated writers.
    // verus-boundary f65495413ca8f29265496d4a805595c8d0f95bdd30026ab1bce163d6a5921608 Expose staged paths and rename errors to publish_install and render its ordered rollback failures.
    pub(super) fn publish(root: &Path, stage: &Path, entries: &[(PathBuf, String)]) -> Result<()> {
        staging::publish_install(
            &mut InstallPublication {
                root,
                stage,
                entries,
            },
            entries.len(),
        )
        .map_err(|(error, recovery)| format!("{error}; rollback errors: {recovery:?}"))
    }
    struct SelectedTools<'a> {
        available: &'a BTreeMap<String, Asset>,
        destinations: BTreeMap<String, String>,
    }

    impl asset_identity::SelectionIndex for SelectedTools<'_> {
        // verus-boundary 824fa7ac12b46e234d15bd09204990e02dc034fedec1f98574acbb1dfca55e96 Insert the selected binary path in BTreeMap and report prior membership to select_members.
        fn insert(&mut self, name: &String, prefix: &str) -> bool {
            self.destinations
                .insert(name.clone(), prefix.to_owned() + name)
                .is_some()
        }

        // verus-boundary 442ce2ba60fba473474211ba06f089c34f48b6cb31e87e8a87399514b38190a7 Read manifest membership from the native ordered asset map for select_members.
        fn contains(&self, name: &String) -> bool {
            self.available.contains_key(name)
        }
    }

    // verus-boundary d1d9f8c0314ea870e4b8eecdfd201dcfacac5b7e2b92c560d3a40459f3e5627b Build the serialized lock from the manifest and the exact destinations admitted by select_members.
    fn adoption(manifest: &Path, r: &Release, origin: Source, members: &[String]) -> Result<Lock> {
        source(&origin)?;
        // release() has already required every platform to publish the same names.
        let available = r
            .platforms
            .values()
            .next()
            .ok_or("invalid release identity")?;
        let mut selected = SelectedTools {
            available,
            destinations: BTreeMap::new(),
        };
        match asset_identity::select_members(members, &mut selected) {
            Ok(()) => {}
            Err(asset_identity::SelectionError::Duplicate) => {
                return Err("duplicate selected member".into());
            }
            Err(asset_identity::SelectionError::Unknown(i)) => {
                return Err(format!("unknown release member: {}", members[i]));
            }
        }
        let l = Lock {
            schema: "chrono-install/v1".into(),
            version: r.version.clone(),
            source: origin,
            manifest: inspect(manifest, "release.json".into())?,
            installers: r
                .platforms
                .iter()
                .map(|(p, t)| (p.clone(), t["chrono-distribution"].clone()))
                .collect(),
            install: selected.destinations,
        };
        lock(&l)?;
        Ok(l)
    }

    // verus-boundary d33bdddc6921bf4fb3ae6a83924a96d770b271cd3723946ca4d957a4b7304657 Encode text for the POSIX single-quoted shell interface using the shell's apostrophe escape.
    fn shell_quote(value: &str) -> String {
        format!("'{}'", value.replace('\'', "'\"'\"'"))
    }

    /// A launcher must reject bad arguments before fetching its first executable.
    // verus-boundary 1d7cc6dc3fc1836d6a0d98dfe09b115c3e2cba334305573205105223ae76f853 Encode the launcher_action truth table as grouped POSIX case arms.
    fn argument_cases(adopt: bool) -> String {
        use asset_identity::{LauncherAction::*, LauncherOption, LauncherValue};
        let mut cases: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for (key, option) in [
            ("host", LauncherOption::Host),
            ("tool", LauncherOption::Tool),
            ("replace", LauncherOption::Replace),
            ("unknown", LauncherOption::Unknown),
        ] {
            for seen in [false, true] {
                for (label, value) in [
                    ("missing", LauncherValue::Missing),
                    ("name", LauncherValue::Name),
                    ("other", LauncherValue::Other),
                ] {
                    let command = match asset_identity::launcher_action(adopt, option, seen, value)
                    {
                        SetHost => "host_root=$2; host_seen=true; shift 2",
                        AddTool => r#"tools="$tools $2"; shift 2"#,
                        SetReplace => "replace=true; shift",
                        MissingHost => "fail 'missing --host-root value'",
                        DuplicateHost => "fail 'duplicate --host-root'",
                        InstallTool => "fail '--tool is only valid for release adoption'",
                        MissingTool => "fail 'missing --tool value'",
                        InvalidTool => "fail 'invalid tool name'",
                        InstallReplace => "fail '--replace is only valid for release adoption'",
                        DuplicateReplace => "fail 'duplicate --replace'",
                        Unknown => r#"fail "unknown option: $1""#,
                    };
                    cases
                        .entry(command)
                        .or_default()
                        .push(format!("{key}:{seen}:{label}"));
                }
            }
        }
        cases
            .into_iter()
            .map(|(command, patterns)| format!("            {}) {command} ;;", patterns.join("|")))
            .collect::<Vec<_>>()
            .join("\n")
    }

    // verus-boundary 3cd2c82e034c396e0ba6a4d7427a21be4520c0de2821d813101b66853c49b2c6 Render launcher_word variants as shell option names and state variable references.
    fn launcher_word_cases() -> String {
        use asset_identity::LauncherOption;
        ["--host-root", "--tool", "--replace"]
            .iter()
            .map(|raw| {
                let (option, seen) = match asset_identity::launcher_word(raw) {
                    LauncherOption::Host => ("host", "$host_seen"),
                    LauncherOption::Tool => ("tool", "false"),
                    LauncherOption::Replace => ("replace", "$replace"),
                    LauncherOption::Unknown => ("unknown", "false"),
                };
                format!("            {raw}) option={option}; seen={seen} ;;")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    // verus-boundary e0f3ad3f1c0b5e9f861788a348303d16db4b8c140d35a9334ec655d1e2f1b2ad Render hash_tool choices as sha256sum or shasum arguments and shell diagnostics.
    fn hash_tool_cases() -> String {
        use asset_identity::HashTool;
        let mut cases = Vec::new();
        for primary in [true, false] {
            for secondary in [true, false] {
                let command = match asset_identity::hash_tool(primary, secondary) {
                    HashTool::Sha256sum => "hash_tool=sha256sum; hash_flags=; hash_value=",
                    HashTool::Shasum => "hash_tool=shasum; hash_flags=-a; hash_value=256",
                    HashTool::Missing => "fail 'sha256sum or shasum is required'",
                };
                cases.push(format!("        {primary}:{secondary}) {command} ;;"));
            }
        }
        cases.join("\n")
    }

    // verus-boundary 3e7604f5c49d3992a275f89ef33a51d54e0c544b0c24d5f7a7400678c182e8e4 Encode the append and default flags returned by adopt_arguments as shell commands.
    fn adoption_cases() -> String {
        let mut cases = Vec::new();
        for replace in [false, true] {
            for (label, explicit) in [("", false), ("supplied", true)] {
                let (append, defaults) = asset_identity::adopt_arguments(replace, explicit);
                let mut ops = Vec::new();
                if append {
                    ops.push(r#"set -- "$@" --replace"#);
                }
                if defaults {
                    ops.push("tools=$default_tools");
                }
                if ops.is_empty() {
                    ops.push(":");
                }
                cases.push(format!("        {replace}:{label}) {} ;;", ops.join("; ")));
            }
        }
        cases.join("\n")
    }

    // verus-boundary fa2e4a5ee6b329847fc8ac53038297e0cd5835b6dd2665636588dd80b9e672d0 Translate integrity_steps into ordered shell file, length and digest operations.
    fn integrity_script() -> String {
        use asset_identity::IntegrityStep;
        asset_identity::integrity_steps().map(|step| match step {
            IntegrityStep::Regular => r#"    [ -f "$1" ] || fail "missing file: $1""#,
            IntegrityStep::Size => r#"    actual_size=$(wc -c < "$1")
    [ "$actual_size" -eq "$3" ] || fail "integrity mismatch: $1""#,
            IntegrityStep::Digest => r#"    actual_hash=$("$hash_tool" ${hash_flags:+"$hash_flags"} ${hash_value:+"$hash_value"} < "$1")
    [ "${actual_hash%% *}" = "$2" ] || fail "integrity mismatch: $1""#,
        }).join("\n")
    }

    /// Generate a launcher from validated declarations; the shell never parses JSON.
    // verus-boundary 204eb3bb634a04c8378ba45d15e957f7d5939afd6acfaef2467947a62e9c9476 Render and chmod POSIX source using release_protocol, launcher_steps and the verified argument and integrity tables.
    fn launcher(
        path: &Path,
        l: &Lock,
        bound_lock: Option<&Asset>,
        native: &BTreeSet<String>,
    ) -> Result<()> {
        lock(l)?;
        let (kind, location, curl) = match &l.source {
            Source::Directory { path } => (
                "directory",
                path.to_str().ok_or("source directory must be UTF-8")?,
                "",
            ),
            Source::Https { base_url, curl } => ("https", base_url.as_str(), curl.as_str()),
        };
        let defaults = l.install.keys().cloned().collect::<Vec<_>>().join(" ");
        let mut declarations = String::new();
        for (name, value) in [
            (
                "mode",
                if bound_lock.is_some() {
                    "install"
                } else {
                    "adopt"
                },
            ),
            ("version", l.version.as_str()),
            ("source_kind", kind),
            ("source_location", location),
            ("curl", curl),
            ("default_tools", defaults.as_str()),
            ("manifest_sha256", l.manifest.sha256.as_str()),
            ("manifest_size", &l.manifest.size.to_string()),
        ] {
            declarations.push_str(&format!("    {name}={}\n", shell_quote(value)));
        }
        if let Some(a) = bound_lock {
            declarations.push_str(&format!(
                "    lock_sha256={}\n    lock_size={}\n",
                shell_quote(&a.sha256),
                a.size
            ));
        }
        let mut installers = String::new();
        for (platform, a) in &l.installers {
            installers.push_str(&format!(
                "        {}) installer_sha256={}; installer_size={} ;;\n",
                shell_quote(platform),
                shell_quote(&a.sha256),
                a.size
            ));
        }
        let mut platforms = String::new();
        for os in ["Darwin", "Linux"] {
            for arch in ["arm64", "aarch64", "x86_64"] {
                if let Some(key) = asset_identity::launcher_platform(os, arch) {
                    platforms.push_str(&format!("        {os}-{arch}) platform={key} ;;\n"));
                }
            }
        }
        let steps = asset_identity::launcher_steps(bound_lock.is_some())
            .map(|name| format!("    {name}"))
            .join("\n");
        let alphabet: String = (0u8..=127)
            .filter(|b| *b != b'-' && asset_identity::allowed_name_byte(*b))
            .chain(std::iter::once(b'-'))
            .map(char::from)
            .collect();
        let (source_arg, fetch) =
            match asset_identity::launcher_source(matches!(l.source, Source::Directory { .. })) {
                asset_identity::LauncherSource::Directory => (
                    r#"    set -- "$@" --source-dir "$source_location""#,
                    r#"    cp -- "$source_location/$1" "$2""#,
                ),
                asset_identity::LauncherSource::Https => (
                    r#"    set -- "$@" --base-url "$source_location" --curl "$curl""#,
                    r#"    "$curl" --disable --fail --location --silent --show-error \
        --proto '=https' --proto-redir '=https' --connect-timeout 30 --max-time 300 \
        --output "$2" --url "${source_location%/}/$1""#,
                ),
            };
        let protocol = asset_identity::release_protocol(
            bound_lock.is_some(),
            native.len(),
            l.installers.len(),
        );
        use asset_identity::ReleaseProtocol;
        let native_command = r#""$installer" launch-release-v1 "$host_root" "$bootstrap_tmp" "$source_kind" "$source_location" "$curl" "$manifest_sha256" "$manifest_size" "$replace" "$default_tools" $tools"#;
        let steps = match protocol {
            ReleaseProtocol::Legacy => steps,
            ReleaseProtocol::Native => {
                format!("    prepare_installer\n    set -f\n    {native_command}")
            }
            ReleaseProtocol::Mixed => {
                let platforms = native
                    .iter()
                    .map(|p| shell_quote(p))
                    .collect::<Vec<_>>()
                    .join("|");
                let dispatch = format!(
                    "    case \"$platform\" in\n        {platforms})\n            set -f\n            {native_command}\n            return 0 ;;\n    esac\n    adopt_manifest"
                );
                steps.replace("    adopt_manifest", &dispatch)
            }
        };
        let rendered = asset_identity::LAUNCHER_TEMPLATE
            .replace(
                "@LEGACY_COMMANDS@",
                if protocol == ReleaseProtocol::Native {
                    ""
                } else {
                    asset_identity::LEGACY_LAUNCHER_COMMANDS
                },
            )
            .replace("@WORDS@", &launcher_word_cases())
            .replace("@NAME_BYTES@", &alphabet)
            .replace("@HASH_TOOLS@", &hash_tool_cases())
            .replace("@SELECTION@", &adoption_cases())
            .replace("@ADOPT_SOURCE@", source_arg)
            .replace("@FETCH_SOURCE@", fetch)
            .replace("@INTEGRITY@", &integrity_script())
            .replace("@PLATFORMS@", platforms.trim_end())
            .replace("@STEPS@", &steps)
            .replace("@ARGUMENTS@", &argument_cases(bound_lock.is_none()))
            .replace("@INSTALLERS@", &installers)
            .replace("@DECLARATIONS@", &declarations);
        fs::write(path, rendered).map_err(|e| e.to_string())?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())
    }

    /// Arguments come from the checksum-bound release launcher after it has acquired this program.
    // verus-boundary b4a3bf91be150a294a942dc50691df253d227bc78a6fa0fa7d98c8a479b83111 Decode native paths and numeric arguments, open the manifest exclusively and execute native_release_steps via run_transaction.
    pub fn launch_release(
        args: &[String],
        report: impl FnMut(Value) -> Result<()>,
    ) -> std::result::Result<(), (u8, Option<String>)> {
        type Failure = (u8, Option<String>);
        // verus-boundary 68465ac4e4449588c1d281e1e89bed06d4834645db39703287eb8748ec6237eb Format bootstrap diagnostics for the release launcher's stderr interface.
        fn bootstrap(message: String) -> Failure {
            (1, Some(format!("E_DISTRIBUTION_BOOTSTRAP: {message}")))
        }
        // verus-boundary f48f295e67512004b96d8033787da9c7605cca33f9ea1ed660210f3a52d8fcda Format distribution errors for the native release launcher.
        fn distribution(message: String) -> Failure {
            (1, Some(format!("E_DISTRIBUTION: {message}")))
        }
        let [
            root,
            stage,
            kind,
            location,
            curl,
            digest,
            length,
            replace,
            defaults,
            tools @ ..,
        ] = args
        else {
            return Err(bootstrap("invalid release handoff".into()));
        };
        let origin = match asset_identity::handoff(kind) {
            asset_identity::SourceMode::Directory => Source::Directory {
                path: location.into(),
            },
            asset_identity::SourceMode::Https => Source::Https {
                base_url: location.clone(),
                curl: curl.clone(),
            },
            asset_identity::SourceMode::Invalid => {
                return Err(bootstrap("invalid release source".into()));
            }
        };
        source(&origin).map_err(bootstrap)?;
        let length = length
            .parse()
            .map_err(|_| bootstrap("invalid manifest size".into()))?;
        let replace = replace
            .parse()
            .map_err(|_| bootstrap("invalid replace option".into()))?;
        let (_, use_defaults) = asset_identity::adopt_arguments(replace, !tools.is_empty());
        let selected = if use_defaults {
            defaults
                .split_ascii_whitespace()
                .map(str::to_owned)
                .collect()
        } else {
            tools.to_vec()
        };
        struct Launch<'a, F> {
            root: &'a Path,
            manifest: PathBuf,
            source: Source,
            digest: &'a String,
            length: u64,
            replace: bool,
            tools: Vec<String>,
            report: F,
        }
        use asset_identity::LaunchStep;
        impl<F: FnMut(Value) -> Result<()>> asset_identity::Transaction<LaunchStep, Failure>
            for Launch<'_, F>
        {
            // verus-boundary 6ec5fad960c7c6e6a6a41df53f59de200dc373d8bff09dcc7d29e5a923844a4f Perform the requested filesystem, curl or reporting operation in native_release_steps. matches_observed_asset checks the manifest.
            fn apply(&mut self, step: LaunchStep) -> std::result::Result<bool, Failure> {
                let mismatch =
                    || bootstrap(format!("integrity mismatch: {}", self.manifest.display()));
                match step {
                    LaunchStep::FetchManifest => match &self.source {
                        Source::Directory { path } => {
                            fs::copy(path.join("release.json"), &self.manifest)
                                .map_err(|e| bootstrap(e.to_string()))?;
                        }
                        Source::Https { base_url, curl } => {
                            use std::os::unix::process::ExitStatusExt;
                            let status = Command::new(curl)
                                .args([
                                    "--disable",
                                    "--fail",
                                    "--location",
                                    "--silent",
                                    "--show-error",
                                    "--proto",
                                    "=https",
                                    "--proto-redir",
                                    "=https",
                                    "--connect-timeout",
                                    "30",
                                    "--max-time",
                                    "300",
                                    "--output",
                                ])
                                .arg(&self.manifest)
                                .arg("--url")
                                .arg(format!("{}/release.json", base_url.trim_end_matches('/')))
                                .status()
                                .map_err(|e| bootstrap(e.to_string()))?;
                            if !status.success() {
                                return Err((
                                    status
                                        .code()
                                        .unwrap_or_else(|| 128 + status.signal().unwrap_or(1))
                                        as u8,
                                    None,
                                ));
                            }
                        }
                    },
                    LaunchStep::Regular => {
                        if asset_identity::regular_file(self.manifest.is_file()).is_err() {
                            return Err(bootstrap(format!(
                                "missing file: {}",
                                self.manifest.display()
                            )));
                        }
                    }
                    LaunchStep::Size => {
                        if fs::metadata(&self.manifest)
                            .map_err(|e| bootstrap(e.to_string()))?
                            .len()
                            != self.length
                        {
                            return Err(mismatch());
                        }
                    }
                    LaunchStep::Digest => {
                        let (digest, length) = file_identity(&self.manifest).map_err(bootstrap)?;
                        if !asset_identity::matches_observed_asset(
                            self.digest,
                            self.length,
                            &digest,
                            length,
                        ) {
                            return Err(mismatch());
                        }
                    }
                    LaunchStep::Adopt => {
                        let outcome = adopt(
                            self.root,
                            &self.manifest,
                            self.source.clone(),
                            &self.tools,
                            self.replace,
                        )
                        .map_err(distribution)?;
                        (self.report)(outcome).map_err(distribution)?;
                    }
                    LaunchStep::Install => (self.report)(install(self.root).map_err(distribution)?)
                        .map_err(distribution)?,
                }
                Ok(true)
            }
        }
        let manifest = Path::new(stage).join("release.json");
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&manifest)
            .map_err(|error| bootstrap(error.to_string()))?;
        let mut launch = Launch {
            root: Path::new(root),
            manifest,
            source: origin,
            digest,
            length,
            replace,
            tools: selected,
            report,
        };
        asset_identity::run_transaction(&asset_identity::native_release_steps(), &mut launch)?;
        Ok(())
    }

    // verus-boundary 6ec34cb76f8987b37b9c7ba511b1a6a5350777e7057463ab0e2659fe806d667c Write the staged lock and launcher and compare filesystem bytes in checked_map order with compare_adoption and same_adoption_contents before publish_install.
    pub fn adopt(
        root: &Path,
        manifest: &Path,
        origin: Source,
        members: &[String],
        replace: bool,
    ) -> Result<Value> {
        let r: Release = read(manifest)?;
        release(&r)?;
        let l = adoption(manifest, &r, origin, members)?;
        let guard = staging::Guard::acquire(root)?;
        let stage = guard.stage()?;
        write(&stage.path().join("lock"), &l)?;
        let bound_lock = inspect(&stage.path().join("lock"), "distribution.json".into())?;
        launcher(
            &stage.path().join("launcher"),
            &l,
            Some(&bound_lock),
            &BTreeSet::new(),
        )?;
        let entries: Vec<(PathBuf, String)> = vec![
            (stage.path().join("lock"), LOCK_PATH.into()),
            (stage.path().join("launcher"), BOOTSTRAP_PATH.into()),
        ];
        crate::mise_install::checked_map(&entries, |(from, dst)| {
            let path = member_path(root, dst)?;
            if staging::compare_adoption(path.exists(), replace)
                && !staging::same_adoption_contents(
                    &fs::read(path).map_err(|e| e.to_string())?,
                    &fs::read(from).map_err(|e| e.to_string())?,
                )
            {
                return Err(format!(
                    "existing adoption differs: {dst}; use --replace for an explicit update"
                ));
            }
            Ok::<(), String>(())
        })?;
        stage.publish(root, &entries)?;
        Ok(value!({"version":l.version,"lock":LOCK_PATH,"bootstrap":BOOTSTRAP_PATH}))
    }
    // verus-boundary f636f51c3ef96316b54e766ad7891f5f5db42db2bb65c96fe147a66ace36d968 Fetch and stage platform payloads admitted by admit_install_platform, destination_file and reusable_file, then call publish_install.
    pub fn install(root: &Path) -> Result<Value> {
        let l: Lock = read(&member_path(root, LOCK_PATH)?)?;
        lock(&l)?;
        let p = platform();
        let bootstrap = l
            .installers
            .get(&p)
            .ok_or_else(|| format!("unregistered platform: {p}"))?;
        let guard = staging::Guard::acquire(root)?;
        let stage = guard.stage()?;
        let manifest = stage.path().join("release.json");
        fetch(&l.source, &l.manifest, &manifest, &stage)?;
        let r: Release = read(&manifest)?;
        release(&r)?;
        let selected = r.platforms.get(&p).map(|members| {
            (
                members,
                members
                    .get("chrono-distribution")
                    .map(Asset::installer_identity),
            )
        });
        let tools = asset_identity::admit_install_platform(
            &l.version,
            &r.version,
            bootstrap.installer_identity(),
            selected,
        )
        .map_err(|err| match err {
            asset_identity::InstallError::Version => "locked release version mismatch",
            asset_identity::InstallError::Platform => "release lacks current platform",
            asset_identity::InstallError::Installer => "locked installer identity mismatch",
        })?;
        let mut entries = Vec::new();
        let mut installed = Vec::new();
        for (n, dst) in &l.install {
            let a = tools
                .get(n)
                .ok_or_else(|| format!("unregistered release member: {n}"))?;
            let to = member_path(root, dst)?;
            if !asset_identity::destination_file(to.exists(), to.is_file()) {
                return Err(format!("destination is not a file: {dst}"));
            }
            // Existing bytes are a cache only after verification; executable mode is part of usable installation.
            if !asset_identity::reusable_file(
                to.is_file(),
                || verify(&to, a).is_ok(),
                || {
                    fs::metadata(&to)
                        .map(|info| info.permissions().mode())
                        .map_err(|e| e.to_string())
                },
            )? {
                let from = stage.path().join(format!("payload-{}", entries.len()));
                fetch(&l.source, a, &from, &stage)?;
                fs::set_permissions(&from, fs::Permissions::from_mode(0o755))
                    .map_err(|e| e.to_string())?;
                entries.push((from, dst.clone()));
            }
            installed.push(value!({"name":n,"path":dst,"sha256":a.sha256,"size":a.size}));
        }
        let report = value!({"schema":"chrono-install-result/v1","version":r.version,"source_commit":r.source_commit,"source_tree":r.source_tree,"platform":p,"manifest":l.manifest,"installed":installed});
        stage.publish(root, &entries)?;
        Ok(report)
    }

    /// mise owns downloading, locking and placement. Its selected source and the bytes present
    /// after installation are independently checked on every call, including warm reuse.
    // verus-boundary 491a223f406bf3725183bc2e79ce0d68b8f8b06a1a2c210cd185f0475e28ed28 Read TOML, invoke mise and inspect canonical paths and file descriptors for selected_pin, matches_pin, managed_member, reuse_payload and installed_identity.
    fn install_http(
        host: &Path,
        pin: &Path,
        repository: &str,
        program: &str,
        reserved: &Path,
    ) -> Result<Value> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let host = fs::canonicalize(host).map_err(|e| e.to_string())?;
        let pin = fs::canonicalize(host.join(pin)).map_err(|e| e.to_string())?;
        if !pin.starts_with(&host) {
            return Err("pin must be inside the host".into());
        }
        name(program)?;
        let (owner, repo) = repository
            .split_once('/')
            .ok_or("expected owner/repository")?;
        name(owner)?;
        name(repo)?;
        let reserved = host.join(reserved);
        let reserved = resolved_path(&reserved)?;
        let Some(platform) =
            asset_identity::http_platform(std::env::consts::OS, std::env::consts::ARCH)
        else {
            return Ok(value!({"installed":false,"reason":"unsupported platform"}));
        };
        let data: toml::Value =
            toml::from_str(&fs::read_to_string(&pin).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        let tool = format!("http:{program}");
        let config = data
            .get("tools")
            .and_then(|x| x.get(&tool))
            .ok_or("missing http tool")?;
        let version = config
            .get("version")
            .and_then(toml::Value::as_str)
            .ok_or("missing tool version")?;
        name(version)?;
        let platforms = config
            .get("platforms")
            .and_then(toml::Value::as_table)
            .ok_or("missing platforms")?;
        let Some(asset) = platforms.get(platform.0) else {
            return Ok(value!({"installed":false,"reason":"unsupported platform"}));
        };
        let url = asset
            .get("url")
            .and_then(toml::Value::as_str)
            .ok_or("missing URL")?;
        let digest = asset
            .get("checksum")
            .and_then(toml::Value::as_str)
            .and_then(|s| s.strip_prefix("sha256:"))
            .ok_or("missing SHA-256")?;
        if !asset_identity::valid_hex(digest.as_bytes(), 64) {
            return Err("invalid SHA-256".into());
        }
        let expected_url = format!(
            "https://github.com/{repository}/releases/download/v{version}/{program}-{}",
            platform.1
        );
        let mise = |args: &[&str]| -> Result<String> {
            let out = Command::new("mise")
                .current_dir(&host)
                .args(args)
                .output()
                .map_err(|e| e.to_string())?;
            if !out.status.success() {
                return Err(format!(
                    "mise {}: {}",
                    args[0],
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
            String::from_utf8(out.stdout)
                .map(|v| v.trim_end().to_owned())
                .map_err(|e| e.to_string())
        };
        for key in ["MISE_DATA_DIR", "MISE_INSTALLS_DIR"] {
            if let Some(path) = std::env::var_os(key) {
                if resolved_path(&host.join(path))?.starts_with(&reserved) {
                    return Err("mise root is reserved".into());
                }
            }
        }
        let records: Vec<Value> =
            serde_json::from_str(&mise(&["ls", "--current", "--json", &tool])?)
                .map_err(|e| e.to_string())?;
        let record = asset_identity::selected_pin(&records)?;
        let source = record["source"]["path"]
            .as_str()
            .ok_or("missing mise configuration path")?;
        if !asset_identity::matches_pin(record["version"].as_str(), version, || {
            fs::canonicalize(source)
                .map(|path| path == pin)
                .map_err(|e| e.to_string())
        })? {
            return Err("mise selected another pin".into());
        }
        let destination = Path::new(
            record["install_path"]
                .as_str()
                .ok_or("missing mise install path")?,
        );
        if !destination.is_absolute() {
            return Err("expected absolute mise install path".into());
        }
        let prefix = destination
            .parent()
            .and_then(Path::parent)
            .ok_or("invalid install path")?;
        let expected = resolved_path(prefix)?
            .join(format!("http-{program}"))
            .join(version);
        let directory = resolved_path(destination)?;
        let collision = asset_identity::overlap(
            directory.starts_with(&reserved),
            reserved.starts_with(&directory),
        );
        if !asset_identity::managed_member(expected == directory, collision, url, &expected_url) {
            return Err("unexpected asset source or installation directory".into());
        }
        mise(&["install", &tool])?;
        let selected = PathBuf::from(mise(&["which", program])?);
        let real = fs::canonicalize(&selected).map_err(|e| e.to_string())?;
        if !asset_identity::managed_member(
            real == directory.join(program)
                && fs::canonicalize(destination).map_err(|e| e.to_string())? == directory,
            collision,
            url,
            &expected_url,
        ) {
            return Err("selected executable escaped its component directory".into());
        }
        let mut file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(
                rustix::fs::OFlags::NOFOLLOW.bits() as i32
                    | rustix::fs::OFlags::NONBLOCK.bits() as i32,
            )
            .open(&selected)
            .map_err(|e| e.to_string())?;
        let info = file.metadata().map_err(|e| e.to_string())?;
        if !staging::reuse_payload(info.is_file().then(|| info.mode())) {
            return Err("expected a regular executable".into());
        }
        let mut hasher = digest_io::IoWrapper(Sha256::new());
        let size = io::copy(&mut file, &mut hasher).map_err(|e| e.to_string())?;
        let observed = hex::encode(hasher.0.finalize());
        let final_info = fs::symlink_metadata(&selected).map_err(|e| e.to_string())?;
        if !asset_identity::installed_identity(
            (info.dev(), info.ino()),
            (final_info.dev(), final_info.ino()),
            digest,
            &observed,
        ) {
            return Err(
                "installed asset changed or its digest differs from the release pin".into(),
            );
        }
        Ok(
            value!({"installed":true,"program":program,"version":version,"path":real,"size":size,"sha256":observed}),
        )
    }

    // verus-boundary f419b7aed886a59433478fb3056fde40bee70811e8f85ba73bd321aa54106b7e Canonicalize each existing ancestor and ask missing_path whether an absent component may be appended.
    fn resolved_path(path: &Path) -> Result<PathBuf> {
        match path.canonicalize() {
            Ok(value) => Ok(value),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let parent = path.parent();
                let name = path.file_name();
                if let Some(error) = asset_identity::missing_path(
                    fs::symlink_metadata(path).is_ok(),
                    parent.is_some(),
                    name.is_some(),
                ) {
                    return Err(error.into());
                }
                Ok(resolved_path(parent.unwrap())?.join(name.unwrap()))
            }
            Err(e) => Err(e.to_string()),
        }
    }

    // verus-boundary e33b9b72fb01d57ad7160153fe6ffadfcb66e40ca81986dbc0c849420982c51d Decode process arguments and paths, then invoke the native command selected by verifier_separator, option_words, product_command and command_option.
    pub fn run(args: &[String]) -> Result<Value> {
        if args == ["--version"] {
            return Ok(value!(concat!(
                "chrono-distribution ",
                env!("CARGO_PKG_VERSION")
            )));
        }
        const USAGE: &str = "expected pack/assemble/adopt/install/maintain, install-http, install-mise, install-fixed-components, install-component-action, fetch-release or fetch-published\n\
            See README.md (English) or README.zh-CN.md (简体中文) for arguments and recovery.";
        let command = args.first().ok_or(USAGE)?;
        let (args, verifier) = match asset_identity::verifier_separator(args) {
            Some(end) => (&args[..end], &args[end + 1..]),
            _ => (args, &[][..]),
        };
        let mut values: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let words = asset_identity::option_words(args)
            .map_err(|index| format!("missing value for {}", args[index]))?;
        for word in words {
            let value = word
                .value
                .map(|index| args[index].clone())
                .unwrap_or_else(|| "true".into());
            values
                .entry(args[word.key].clone())
                .or_default()
                .push(value);
        }
        use asset_identity::ProductCommand;
        let command = asset_identity::product_command(command).ok_or(USAGE)?;
        for (k, v) in &values {
            if !asset_identity::command_option(&command, k, v.len()) {
                return Err(format!("unknown/duplicate option: {k}"));
            }
        }
        let get = |key: &str| -> Result<&str> {
            values
                .get(key)
                .and_then(|v| v.first())
                .map(|s| s.as_str())
                .ok_or_else(|| format!("missing {key}"))
        };
        let origin = || -> Result<Source> {
            match asset_identity::source_mode(
                values.contains_key("--source-dir"),
                values.contains_key("--base-url"),
                values.contains_key("--curl"),
            ) {
                asset_identity::SourceMode::Directory => Ok(Source::Directory {
                    path: PathBuf::from(get("--source-dir")?)
                        .canonicalize()
                        .map_err(|e| e.to_string())?,
                }),
                asset_identity::SourceMode::Https => Ok(Source::Https {
                    base_url: get("--base-url")?.into(),
                    curl: get("--curl")?.into(),
                }),
                _ => Err("choose one source: --source-dir or --base-url with --curl".into()),
            }
        };
        match command {
            ProductCommand::Pack => pack(
                Path::new(get("--root")?),
                Path::new(
                    values
                        .get("--asset-root")
                        .map(|v| v[0].as_str())
                        .unwrap_or(get("--root")?),
                ),
                Path::new(get("--plan")?),
                Path::new(get("--output")?),
            ),
            ProductCommand::Assemble => {
                let promotion = asset_identity::promotion(
                    values.get("--from-version").and_then(|v| v.first()),
                    values.get("--version").and_then(|v| v.first()),
                )
                .map_err(|_| "--from-version and --version must be supplied together")?;
                assemble(
                    &values
                        .get("--input")
                        .ok_or("missing --input")?
                        .iter()
                        .map(PathBuf::from)
                        .collect::<Vec<_>>(),
                    Path::new(get("--output")?),
                    origin()?,
                    promotion,
                )
            }
            ProductCommand::Install => install(Path::new(get("--host-root")?)),
            ProductCommand::InstallHttp => install_http(
                Path::new(get("--host-root")?),
                Path::new(get("--pin")?),
                get("--repository")?,
                get("--program")?,
                Path::new(get("--reserved")?),
            ),
            ProductCommand::FetchPublished => fetch_published(
                get("--repository")?,
                get("--tag")?,
                get("--asset")?,
                Path::new(get("--output")?),
                verifier,
            ),
            ProductCommand::FetchRelease => fetch_release(
                get("--repository")?,
                get("--tag")?,
                get("--asset")?,
                Path::new(get("--output")?),
                values.get("--curl").map_or("curl", |v| v[0].as_str()),
                values.get("--sha256").map(|v| v[0].as_str()),
                values.get("--expected-json").map(|v| v[0].as_str()),
            ),
            ProductCommand::Maintain => {
                let seconds = get("--keep-seconds")?
                    .parse::<u64>()
                    .map_err(|e| e.to_string())?;
                let removed = staging::maintain(Path::new(get("--host-root")?), seconds)?;
                Ok(value!({"removed":removed}))
            }
            ProductCommand::Adopt => {
                let s = origin()?;
                adopt(
                    Path::new(get("--host-root")?),
                    Path::new(get("--manifest")?),
                    s,
                    values.get("--tool").ok_or("missing --tool")?,
                    values.contains_key("--replace"),
                )
            }
        }
    }
}
