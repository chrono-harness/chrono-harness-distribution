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

The default `pinned` strategy uses [the mise configuration](../.config/mise/conf.d/chrono-harness.toml). In [template answers](template-answers.yml), `tool_versions` selects `stable`, `preview` or an exact tag per tool. For a temporary switch run `CHRONO_TOOL_CHANNEL=preview mise run harness-setup` for the latest preview of each selected organization tool. Substitute `stable` or an exact `v` tag as needed. Run ordinary setup to restore the repository choices. [CI installation](ci/install.sh) installs registered check tools. The same rules apply on branches, tags and detached HEAD.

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
