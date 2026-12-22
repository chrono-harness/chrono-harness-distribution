# chrono-harness-distribution operations

[简体中文](USAGE.zh-CN.md) · [Product guide](../README.md) · [Contributor guide](../CLAUDE.md) · [Component directory](https://github.com/chrono-harness/chrono-harness-main)

Build release manifests, generate installers and verify installed tools. Open day-to-day PRs against `dev`. Stable releases come from `main`.

## Set up a checkout

From the repository root, run

```sh
mise trust
mise run harness-setup
```

Repeat setup at the start of a task. It refreshes the root instructions. After success reread [AGENTS.md](../AGENTS.md), the alias of [CLAUDE.md](../CLAUDE.md). On failure inspect the diagnostic and keep the last guide until setup succeeds.

Ordinary setup resolves the latest public stable release of each selected organization command and records versions and platform digests in `.chrono-harness/state/tool-selection/versions.toml`. The [installer](install-tools.sh) starts the repository's bundled Distribution and uses the fixed Host Release resolver in the [request](installer/request.json). The commands selected for this checkout can have different versions from both.

For a per-command exception, set `tool_versions` in the [template answers](template-answers.yml) and keep the request in sync. For one invocation use `CHRONO_TOOL_CHANNEL=preview mise run harness-setup`, or substitute `stable` or an exact `v` tag. If selection fails before publication, the previous receipt stays in use. Correct the input and repeat ordinary setup to restore the repository choices. The same rules apply on branches, tags and detached HEAD.

[Check installation](ci/install.sh) uses its own [registered recipe](../.config/mise/conf.d/chrono-harness.toml) and CI updates pinned Actions separately. Setup retains the Rust and Verus pair.

<a id="本仓验证"></a>

## Verify a change

Run `mise exec -- ./check.sh` from the root. [Product source](../crates/distribution) and [native tests](../crates/distribution-tests) are separate. The native entry uses Bash 3.0 or newer for `set -o pipefail` and Git 2.29 or newer for `fetch --no-write-fetch-head` when preparing fixed commits. Checks retain actual tool versions and failure diagnostics.

Proof operations install the launcher from a pinned, verified Verus release. Routes checks executable digests within that package. [projects.json](projects.json) identifies proof outputs.

Native checks launch compilation and tests with `chrono-host-bootstrap native-scratch run PROGRAM [ARG ...]`. The child reads its private directory from `CHRONO_NATIVE_SCRATCH`. Successful runs can release that directory once readers exit. Failed or interrupted runs retain it for 86400 seconds and longer while leased. Copy any needed diagnostics within the window and verify digests. Run `mise run harness-maintain-checks` to maintain both reports and compilation directories.

## Track a pull request

Run `mise exec -- chrono-pr pr-reminders` for local reminders, then `mise exec -- chrono-pr pr-status --pr NUMBER --head-sha SHA` to query GitHub for that PR and exact head.

## Change the project language

In a clean checkout choose English or Simplified Chinese with the pinned Copier version. Commit the generated files and answers together.

```sh
uvx --from copier==9.19.1 copier update --vcs-ref :current: --answers-file .chrono-harness/template-answers.yml --skip-answered --ask language
```

<a id="工作树自动维护"></a>

## Automatic worktree maintenance

In the primary checkout, `mise run harness-setup` installs the [pinned maintenance worker](maintenance-worker.toml). It checks [this repository’s policy](cleanup.json) every two hours. After six consecutive idle hours in a linked worktree, the worker checks for active users and preserves the source before cleanup. The original branch stays in place. Protected directories remain until their protection clears. For [recovery](https://github.com/chrono-harness/chrono-harness-worktree/blob/v0.1.36/README.md#到期工作树在哪一轮进入清理), use the receipt’s original commit, index and working tree references.

CI and linked worktrees skip worker installation. `CHRONO_WORKTREE_TIMER=off mise run harness-setup` skips it for one invocation. To disable an existing service, run `mise exec -- chrono-worktree host-maintenance-uninstall --host-root . --label-prefix chrono.worktree` from the primary checkout.
