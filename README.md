# chrono-harness-distribution

[简体中文](README.zh-CN.md) · [Development and checks](.chrono-harness/USAGE.md) · [Product specification](spec/catalog.json)

Build release manifests, generate installers and verify installed tools with `chrono-distribution`.

## Install for the first time

Download your platform binary and `SHA256SUMS` from the same [standalone release](https://github.com/chrono-harness/chrono-harness-distribution/releases). Verify the digest before installing outside the worktree. Commands write JSON results to stdout and diagnostics to stderr.

Check the installed version. With a verified, pinned release’s `install.sh`, replace `NAME` with a manifest member. Repeat `--tool` for additional members or omit it to install the full selection.

```sh
chrono-distribution --version
sh install.sh --host-root . --tool NAME
```

Successful `install` returns `chrono-install-result/v1` on stdout with the release identity, platform and each tool’s path, size and SHA-256. Persist the output in your own storage if you need an installation record.

## Package, assemble and adopt

Use local files throughout with an offline directory. Replace uppercase arguments with paths or member names. Repeat `--input` for multiple platforms. For HTTPS replace `--source-dir DIR` with `--base-url URL --curl PATH`.

```sh
chrono-distribution pack --root ROOT --plan PLAN --output PLATFORM
chrono-distribution assemble --input PLATFORM --output RELEASE --source-dir DIR
chrono-distribution adopt --host-root ROOT --manifest FILE --source-dir DIR --tool NAME
chrono-distribution install --host-root ROOT
```

The five core operations, including maintenance, share release, installation and source constraints. Packaging checks a clean Git tree before starting and checks cleanliness and the original commit again before publication. The assembled `install.sh` selects a platform installer, verifies it and the manifest, then adopts. The launcher generated during adoption checks the host lockfile first, verifies the installer and installs. Both scripts compare declared length before SHA-256.

Assembly reads verified platform declarations without running foreign binaries. Linux ELF and macOS Mach-O installers declaring `launch-release-v1` fetch the manifest, check the file, size and SHA-256 in order, then adopt and install. Mixed releases use the existing `adopt` and `install` interfaces on older platforms. The host shell still checks arguments, identifies the platform and verifies the first executable before launch.

## Download and verify assets

For a standalone GitHub Release pinned through mise HTTP, run `chrono-distribution install-http --host-root . --pin PATH --repository OWNER/REPO --program NAME --reserved DIR`. Executable names are `NAME-linux-x86_64`, `NAME-linux-aarch64`, `NAME-macos-x86_64` or `NAME-macos-aarch64`. The installer checks the platform URL and expected SHA-256 from the pinned TOML before delegating to mise. On each reuse it recomputes SHA-256 from disk and checks ownership of the version directory and actual file. Reserve the other host installer’s directory with `--reserved`. A missing platform asset returns `installed: false`.

For one asset run `chrono-distribution fetch-release --repository OWNER/REPO --tag TAG --asset NAME --output FILE --sha256 HEX`. To compare a complete JSON document use `--expected-json EXPECTED.json` in place of the digest. Only verified content replaces the output. HTTP 618 triggers a fresh lookup at the original release URL, up to three attempts.

If you hold the identity of a manifest inside the package, run `chrono-distribution fetch-published --repository OWNER/REPO --tag TAG --asset NAME --output FILE -- VERIFIER [ARG...]`. The authenticated GitHub CLI reads the published tag and complete asset inventory and downloads by asset ID into staging. After checking declared size and any supplied SHA-256, the command appends the staged path to your read-only verifier’s arguments. Return the verdict by exit status. Atomic replacement occurs only after every check passes.

## Install multiple tools and manage receipts

Copier hosts run `chrono-distribution install-mise --host-root ROOT --request PATH`. The request lives under the host by default. To distribute it with the launcher, use `--host-root ROOT --request-root DIR --request PATH`. The relative path must be within the chosen directory. Configuration and receipts always live under ROOT.

The request lists repositories and channels for each selected command and pins the resolver version and both platform SHA-256 values. Install the declared tools, verify the actual files, publish the selection and bind registered programs in that order. Success preserves external installer output. A failed subcommand returns its exit status. Use `CHRONO_TOOL_CHANNEL` to override the channel temporarily with stable, preview or an exact tag.

For version receipts, default exact tags can use the host’s `chrono-harness.toml` directly. Command name, version, repository and GitHub URLs for both platforms must match and supply full SHA-256 values. Replace the previous receipt only after verifying installed files. Missing matching recipes fall back to release lookup. Explicit channel overrides, dynamic channels and published mise override files keep the normal selection process.

With `"selection": "receipt"` set `"bind_receipt_inputs": true` to snapshot the pinned recipe and recheck it and the actual request before publication. Either input changing fails installation and preserves the old receipt. Nonempty receipts record both raw SHA-256 values together. `_chrono_pins_sha256` covers `.config/mise/conf.d/chrono-harness.toml` and `_chrono_request_sha256` covers the request under `--request-root`. Consume the selection only when both inputs still match. Ordinary installs without overrides remove stale receipts.

### Reproduce host diagnostics

Register original shell line numbers in `command_lines.channel` to check exact tags with host grep and `command_lines.platform` to read the platform with uname. Missing command diagnostics use the launcher’s `CHRONO_PUBLIC_SH_ENTRY`. For channel functions in sourced files, register their path in `channel_definition` for macOS shell diagnostics.

The entry repository uses `"selection": "host-receipt"` and `"bind_registered": true`. The request pins the resolver and both platform digests. It interprets GitHub pagination with `--page-state` and generates recipes with `--fresh-mise-tool`. Host `mise config get` supplies the actual versions and checksums. After installation and verification, publish `versions.toml`, create `.chrono-harness/bin`, read `tools` from `.chrono-harness/config.json` and bind programs in registration order. Installation failures preserve the old receipt. For registration failures inspect the new receipt.

Launchers pass `CHRONO_PUBLIC_SH_ENTRY=$0`. Record the original mise settings and individual registration reads in `mise_settings_line` and `registry_line`. Hosts can register platform checks, temporary directory creation, receipt publication, program binding and exit cleanup positions in `command_lines`. Rust runs host commands at the corresponding stage and uses the launcher path and line for missing commands or permission failures.

Green templates use `ignore_ci_fixed_pins: true` to generate receipts from the current selection. Development templates use `--fresh-mise-tool`. Default templates set `resolver.output: "mise-tool-with-sed"`, use `--mise-tool` to write temporary `release.toml`, then use the original sed command to append the current download identifier to URLs and write the mise recipe. Register diagnostic positions in `command_lines.resolve` and `command_lines.refresh_recipe`.

<a id="github-发行查询"></a>

## Query GitHub releases

For dynamic selection `install-mise` uses the first nonempty `GITHUB_TOKEN` or `GH_TOKEN`. Otherwise it queries `gh auth token --hostname github.com` once. Developers signed in to gh can run the host’s `mise run harness-setup`. Public releases remain accessible anonymously without gh or a login. Failed authenticated requests retain the failure and existing receipt.

Direct pagination passes the authorization header on stdin to curl for api.github.com. Only the digest-verified resolver receives credentials for delegated page downloads. Fixed public files, redirects and other tools never receive tokens obtained from gh. Fully pinned installs needing no lookup skip gh.

## Install fixed components for historical hosts

Current workflows run `chrono-distribution install-fixed-components --action ACTION --bindings BINDINGS`. ACTION points to the historical host’s fixed-components/action.yml. A missing Action exits 0. Read BINDINGS from the current trusted workflow revision, for example `{"components":[{"repository":"chrono-harness/chrono-harness-runner","program":"chrono-harness","environment":"CHRONO_CI_HARNESS_EXECUTABLE"}]}`. The caller binds the provenance of the historical host commit.

Read each component’s mise.toml at its full commit in Action selection order, retain original recipes under RUNNER_TEMP and check platform binary SHA-256 values and permissions. Append GITHUB_ENV once after all components succeed. Later steps use the corresponding CHRONO_CI_*_EXECUTABLE variables. RUNNER_OS and RUNNER_ARCH determine the platform. Historical fixed uses, direct executable environment mappings and corresponding printf publication are supported. Unknown declarations and integrity failures exit 1, unsupported platforms exit 2 and download failures retain curl status.

For GitHub Actions locks pass `--actions-lock PATH --workflow WORKFLOW` and register positive `owner_id` and `repo_id` values in BINDINGS. The installer checks the full component commits and repository identities in the native workflow lock before installation.

## Diagnose and recover

For `E_USAGE` supply valid UTF-8 at the reported argument index. For `E_DISTRIBUTION` inspect the original cause. Check command spelling and option pairs for missing arguments. Stop replacement on digest mismatch and confirm the tag, platform and manifest. For HTTP 401 or 403 check credentials and quota. For 429 wait until the limit resets.

Native adopt and install share a host installation lock. Retry interrupted installation with the same version. Downloads stage under `.chrono-harness/distribution-work/`. Run `chrono-distribution maintain --host-root . --keep-seconds 86400` to remove eligible directories after the window in seconds. Stdout reports the count. Hold a shared lock on the private directory while reading and copy needed originals within the window. Inspect existing destinations and recovery backups before retrying interrupted publication or failed replacement. Confirm ownership of older locks and unregistered directories against the originating operation.

<a id="本地检查产物"></a>

## Retain local check results

Units and aggregate checks publish originals in their own directories. After the judge reads the Verus library and dependency file, successful operations release both. Reports last 24 hours. Preserve relative paths when copying reports and referenced originals outside the checkout and read them back there.

Run `mise run harness-maintain-checks` for one maintenance pass. Expired successful reports are released after reading and delivery obligations end. Later passes reclaim unreferenced originals. Expired files remain on disk until another event or maintenance pass.

## Develop and understand verification

Build with `cargo build --locked --manifest-path crates/distribution/Cargo.toml`. After [setup](.chrono-harness/USAGE.md), run `mise exec -- ./check.sh`. Git changes to release assets or launchers select Verus proofs for identity, independent expectations and launcher models alongside dependency origin checks, native builds and installation cases.

Production and independent Verus roots cover command options, manifest admission, observed asset identities, both launcher sequences, rollback and staging cleanup. Parse arguments positionally and require a fixed prefix and unique lock destination name. Delete only after expiry, lease acquisition, marker ownership checks and a complete inventory. One source defines release launcher argument classes, hash tool precedence, source types and verification order. Git, JSON decoding, POSIX shell, OS locking and renaming, SHA-256 and download commands supply external observations. Native cases and real publication verify their calls and results.

Update behavior, acceptance and prerequisites in the implementation PR. Run `mise exec -- chrono-spec list distribution` in the entry repository to browse the indexed version. See the [authoritative catalog](spec/catalog.json) and [SPEC protocol](https://github.com/chrono-harness/chrono-harness-main/blob/dev/spec/graph.md).
