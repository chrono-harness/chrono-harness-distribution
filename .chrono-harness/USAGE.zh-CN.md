# chrono-harness-distribution 使用说明

[English](USAGE.md) · [产品说明](../README.zh-CN.md) · [中文规则](../CLAUDE.zh-CN.md)

组件的用途、开发仓库和示例见 [Chrono Harness 用户与开发者入口](https://github.com/chrono-harness/chrono-harness-main)。

构建发布清单、生成安装器并验证安装。

开发分支为 `dev`。日常 PR 合入开发分支，正式版从 `main` 发布。

## 准备工作区

首次检出运行 `mise trust` 和 `mise run harness-setup`。普通安装为每个已选组织命令解析最新公开正式版，将版本和平台摘要写入 `.chrono-harness/state/tool-selection/versions.toml`。[安装入口](install-tools.sh) 启动仓内自带的 Distribution，并使用[请求](installer/request.json)中固定的 Host Release 解析器。工作区最终选中的这两个命令可以各自使用不同版本。

若需单独指定命令版本，在[模板答案](template-answers.yml)中设置 `tool_versions` 并同步安装请求。临时运行 `CHRONO_TOOL_CHANNEL=preview mise run harness-setup`，也可将 `preview` 换成 `stable` 或精确的 `v` 标签。选版在发布新收据前失败时，旧收据仍然生效。修正输入后再次运行普通安装即可恢复本仓选择。各分支、标签和 detached HEAD 使用相同规则。

[检查工具安装入口](ci/install.sh) 读取独立的[登记配方](../.config/mise/conf.d/chrono-harness.toml)，CI 单独更新固定的 Action。普通安装保留 Rust 与 Verus 的版本配对。

开始任务时运行 `mise run harness-setup` 刷新根指南，成功后重新阅读本仓的 `AGENTS.md` 或 `CLAUDE.md`。失败时先看诊断，保留上次指南直到刷新成功。完整中文规则和本仓开发步骤见 [中文指南](../CLAUDE.zh-CN.md)。

## 跟踪拉取请求

用 `mise exec -- chrono-pr pr-reminders` 查看本地提醒，再运行 `mise exec -- chrono-pr pr-status --pr NUMBER --head-sha SHA` 查询 GitHub。

## 本仓验证

产品位于 [`crates/distribution`](../crates/distribution)。原生测试位于 [`crates/distribution-tests`](../crates/distribution-tests)。在仓库根目录运行 `mise exec -- ./check.sh` 执行本仓的检查。

原生入口使用 Bash 3.0 起提供的 `set -o pipefail`。本地检查在准备固定提交时使用 Git 2.29 起提供的 `fetch --no-write-fetch-head`。检查保留实际工具版本和命令失败诊断。

证明操作从固定且已校验的 Verus 发行包安装启动器。Routes 核对包内可执行文件的摘要，证明的输出身份见 [projects.json](projects.json)。

原生检查入口用 `chrono-host-bootstrap native-scratch run PROGRAM [ARG ...]` 启动编译或测试。子程序从 `CHRONO_NATIVE_SCRATCH` 取得本次专用目录。成功且读者退出后即可回收；失败或中断的目录保留 86400 秒，仍持租约时继续保全。需要留存的诊断应在窗口内转存并核对摘要。 本仓现有的 `mise run harness-maintain-checks` 同时执行报告和编译目录的维护。

## 切换项目语言

要切换项目语言，在干净的工作区运行以下命令选择英文或简体中文。将生成文件和答案一起提交。

```sh
uvx --from copier==9.19.1 copier update --vcs-ref :current: --answers-file .chrono-harness/template-answers.yml --skip-answered --ask language
```

## 工作树自动维护

在主检出运行 `mise run harness-setup` 会安装[固定版本](maintenance-worker.toml)的维护程序，每两小时检查一次[本仓登记](cleanup.json)。关联工作树连续闲置六小时后，维护程序核对使用者并先保全源码。原分支保持不变。未解除保护的目录继续保留。需要恢复时按[工作树恢复说明](https://github.com/chrono-harness/chrono-harness-worktree/blob/v0.1.36/README.md#到期工作树在哪一轮进入清理)读取回执中的原提交、暂存和工作区引用。

CI 和关联检出跳过安装。`CHRONO_WORKTREE_TIMER=off mise run harness-setup` 只跳过本次安装。停用已有服务请从主检出执行 `mise exec -- chrono-worktree host-maintenance-uninstall --host-root . --label-prefix chrono.worktree`。
