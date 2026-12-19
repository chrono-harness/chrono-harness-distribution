# chrono-harness-distribution

[English](README.md) · [开发与检查](.chrono-harness/USAGE.zh-CN.md) · [中文规范](spec/catalog.zh-CN.json)

构建发布清单、生成安装器并验证安装。

## 首次安装

使用仓库的独立发行安装 `chrono-distribution`。下载对应平台的二进制和 `SHA256SUMS`，核对摘要后安装在工作树外。命令的 JSON 成果写入标准输出，诊断写入标准错误。

先确认已安装的命令版本。使用已核对的固定发行 `install.sh`，把 `NAME` 换成清单中的工具名。重复 `--tool` 可多选，省略时安装清单中的工具。

```sh
chrono-distribution --version
sh install.sh --host-root . --tool NAME
```

安装成功时，`install` 在 stdout 返回 `chrono-install-result/v1`，包含发行身份、平台和各工具的路径、长度、SHA-256。需要留存结果的调用方可将此次输出写入自己的持久存储。

## 打包、合包与采用

以下是离线目录方式。把大写参数替换为实际路径或工具名。多平台合包重复 `--input`。在线来源用 `--base-url URL --curl PATH` 替换 `--source-dir DIR`。

```sh
chrono-distribution pack --root ROOT --plan PLAN --output PLATFORM
chrono-distribution assemble --input PLATFORM --output RELEASE --source-dir DIR
chrono-distribution adopt --host-root ROOT --manifest FILE --source-dir DIR --tool NAME
chrono-distribution install --host-root ROOT
```

发行清单、安装声明和来源约束由五条命令共同消费。打包时先核 Git 清洁状态，发布前再核清洁状态及原提交。合包生成的 `install.sh` 按平台选择安装器，校验安装器和清单后执行采用。宿主采用生成的启动器先核锁文件，再校验安装器并执行安装。两种脚本均按声明先比较文件长度，再比较 SHA-256。

合包时读取已校验的各平台安装器声明。声明 `launch-release-v1` 的 Linux ELF 或 macOS Mach-O 程序自行取得发布清单，依次核对文件、长度和 SHA-256，再执行采用及安装。与旧版一起合包时，按对应平台原有的 `adopt` 和 `install` 接口调用。组装无需运行其他平台的程序。启动前仍由宿主的 sh 检查参数、找到平台并校验首个可执行文件。离线目录来源在整个过程中使用本地文件。

## 下载和验证发行资产

独立 GitHub Release 使用 mise HTTP pin 时，运行 `chrono-distribution install-http --host-root . --pin PATH --repository OWNER/REPO --program NAME --reserved DIR`。平台的可执行文件名采用 `NAME-linux-x86_64`、`NAME-linux-aarch64`、`NAME-macos-x86_64` 或 `NAME-macos-aarch64`。命令从固定 TOML 校验平台 URL 与预期 SHA-256，再委托 mise 安装。每次复用都从文件重新计算 SHA-256，并校验版本目录和实际文件的归属。宿主其他安装器的目录由 `--reserved` 提供。无此平台资产时返回 `installed: false`。

从 GitHub Release 取单个资产时，运行 `chrono-distribution fetch-release --repository OWNER/REPO --tag TAG --asset NAME --output FILE --sha256 HEX`。比较发布的 JSON 与本地完整文档时，使用 `--expected-json EXPECTED.json`。通过校验后才替换输出。HTTP 618 时从原发布入口重新取址，最多三次。

调用方持有包内清单身份时，运行 `chrono-distribution fetch-published --repository OWNER/REPO --tag TAG --asset NAME --output FILE -- VERIFIER [ARG...]`。该入口使用已认证的 GitHub CLI 读取已发布标签和完整资产列表，按资产 ID 下载暂存文件。它核对发布方声明的长度及提供的 SHA-256，再把暂存路径作为最后一个参数传给调用方的只读校验命令。命令须以退出码报告结果。校验全部通过后才原子替换 FILE。

## 宿主安装与收据

Copier 宿主的多工具 mise 安装入口为 `chrono-distribution install-mise --host-root ROOT --request PATH`。默认从宿主读取 PATH。随启动器分发请求时，使用 `--host-root ROOT --request-root DIR --request PATH` 从 DIR 读取请求。PATH 必须是所选目录内的相对成员。安装配置与收据始终位于 ROOT 中。请求列出每个选装命令的仓库、通道，以及选版器的版本和两个平台 SHA-256。它先安装宿主声明的工具，核对实际文件，再发布选择并绑定登记的程序。成功时保留外部安装命令的输出，子命令失败时返回其退出码。宿主可用 `CHRONO_TOOL_CHANNEL` 临时指定 stable、preview 或精确标签。

使用版本收据时，默认的精确标签可以直接使用宿主的 `chrono-harness.toml`。要求命令名、版本、仓库及两个平台的 GitHub 下载地址相符，且均有完整的 SHA-256。安装后仍验证实际文件，验证成功后才更新原收据。缺少匹配配方时继续查询发行信息。显式指定 `CHRONO_TOOL_CHANNEL`、动态频道和发布 mise 覆盖文件时保持原有选版方式。

使用 `"selection": "receipt"` 的宿主可在安装请求中设置 `"bind_receipt_inputs": true`。安装器使用固定配方的快照，发布前核对配方和实际读取的请求文件。任一文件变化时安装失败并保留原收据。非空收据在同一次发布中写入两项原始字节的 SHA-256，`_chrono_pins_sha256` 对应 `.config/mise/conf.d/chrono-harness.toml`，`_chrono_request_sha256` 对应 `--request-root` 下的请求。使用方仅在两项都与当前输入匹配时采用这份选版。普通安装未产生覆盖项时移除旧收据。

宿主可在 request 的 `command_lines.channel` 和 `command_lines.platform` 登记原 sh 命令的行号。声明前者时，安装器用宿主 grep 核对精确标签；声明后者时，安装器从 uname 读取实际平台。缺失命令的诊断使用启动器传入的 `CHRONO_PUBLIC_SH_ENTRY`。原通道函数来自 sourced 文件的宿主可用 `channel_definition` 登记该路径，供 macOS sh 风格的诊断使用。

入口仓的安装请求选择 `"selection": "host-receipt"` 和 `"bind_registered": true`。此模式使用请求中固定的选版器及其两平台摘要，按 `--page-state` 读取 GitHub 的分页响应，再用 `--fresh-mise-tool` 生成配方。宿主的 `mise config get` 提供实际版本与校验和。安装和校验完成后先发布 `versions.toml`，再创建 `.chrono-harness/bin`、读取 `.chrono-harness/config.json` 的 `tools`，按登记顺序绑定程序。安装失败会保留原收据，登记失败可从已发布的新收据继续排查。启动脚本通过 `CHRONO_PUBLIC_SH_ENTRY=$0` 提供本次调用路径，`mise_settings_line` 和 `registry_line` 分别记录原脚本查询 mise 设置、读取单份登记的行号。宿主还可在 `command_lines` 中登记平台检查、临时目录、收据发布、程序绑定和退出清理的原命令行号。Rust 在同一阶段运行宿主命令，并将启动路径和登记行号用于找不到命令或缺少执行权限的诊断。

绿色模板的安装请求通过 `ignore_ci_fixed_pins: true` 指定始终按本次选择生成收据。开发模板使用选版器的 `--fresh-mise-tool`。默认模板登记 `resolver.output: "mise-tool-with-sed"`，先用 `--mise-tool` 写出临时 `release.toml`，再由原 `sed` 把本次下载标识追加到 URL，并把结果写入 mise 配方。宿主在 `command_lines.resolve` 与 `command_lines.refresh_recipe` 登记这两次命令的原始诊断位置。

## GitHub 发行查询

运行 `install-mise` 时，动态选版先使用非空的 `GITHUB_TOKEN`，其次使用 `GH_TOKEN`。两者都没有时，只查询一次 `gh auth token --hostname github.com`。本机已经登录 gh 的开发者可直接运行宿主的 `mise run harness-setup`。没有 gh 或未登录时，公开发行仍可匿名查询。认证请求失败时保留失败和已有收据。

直接分页时，认证头通过标准输入发送给访问 api.github.com 的 curl。委托分页时，只有通过摘要校验的选版程序在下载分页时接收查询到的凭据。固定公开文件、重定向和其他工具不会收到从 gh 取得的令牌。完全使用固定版本且无需发行查询时不调用 gh。

## 安装历史工作流的固定组件

历史宿主的固定组件由当前工作流调用 `chrono-distribution install-fixed-components --action ACTION --bindings BINDINGS` 安装。ACTION 是历史宿主的 fixed-components/action.yml。文件缺席时退出 0。BINDINGS 从当前受信工作流修订读取，格式为 `{"components":[{"repository":"chrono-harness/chrono-harness-runner","program":"chrono-harness","environment":"CHRONO_CI_HARNESS_EXECUTABLE"}]}`。调用方负责绑定历史宿主提交的来源。

程序按 Action 的选择顺序从各组织组件的完整提交读取 mise.toml，在 RUNNER_TEMP 留存原配方，核验所选平台每个发行程序的 SHA-256 和权限。所有组件成功后一次追加 GITHUB_ENV，后续步骤即可使用对应的 CHRONO_CI_*_EXECUTABLE。平台取 RUNNER_OS 和 RUNNER_ARCH。支持历史清单中的固定 uses、直接 executable 环境映射和对应的 printf 发布格式。未知声明和校验错误退出 1，平台不受支持退出 2，下载故障保留 curl 的退出码。

宿主已用 GitHub Actions 锁登记组件时，传入 `--actions-lock PATH --workflow WORKFLOW`。BINDINGS 为各仓登记正整数 `owner_id` 和 `repo_id`。安装前逐项核对该工作流原生锁中的完整组件提交和仓库身份。

## 排查与恢复

`E_USAGE` 表示参数不是有效的 UTF-8，按提示位置修正。`E_DISTRIBUTION` 后保留原始原因。缺少参数时检查命令名和成对选项，摘要不符时停止替换，检查标签、平台和发布清单。收到 401 或 403 时核对凭据与配额，429 时等待限流解除。

原生 adopt/install 共用宿主安装锁。安装中断后可用同一版本重试。准备中的下载位于 `.chrono-harness/distribution-work/` 的专用目录，宿主的维护执行者可调用 `chrono-distribution maintain --host-root . --keep-seconds 86400`，单位为秒。需要保留的原件应在窗口内转存，读取期间可对专用目录持共享锁。命令在 stdout 返回本轮清理的目录数。发布中断或替换失败时应先检查原有目的地和恢复目录中的备份。旧版本留下的锁与未登记的目录需要按其原操作核实归属。

## 本地检查产物

本仓的单元和汇总检查在各自的业务目录发布原件。判官读回本次 Verus 编译库及依赖文件后，成功的操作会释放这两份文件。检查报告的保留窗口为 24 小时，需要长期保存的报告及其引用原件须在窗口内按相对路径转存，并在检出外读回。

运行 `mise run harness-maintain-checks` 可执行一轮本仓的检查产物维护。已到期的成功报告在读取和交付义务结束后释放，后续维护轮次回收失去引用的原件。没有业务事件或显式维护时，到期的文件会继续占用磁盘。

## 开发与验证边界

使用 `cargo build --locked --manifest-path crates/distribution/Cargo.toml` 构建。按[使用说明](.chrono-harness/USAGE.zh-CN.md)安装后，`mise exec -- ./check.sh` 按 Git 变更执行登记的检查。发行资产或启动器变更会选中资产身份、独立预期及启动器模型的 Verus 证明，以及依赖来源检查、原生构建和安装用例。

生产与独立 Verus 根覆盖命令选项、清单准入、已观察的资产身份、两种启动器的步骤顺序、安装回滚和暂存回收条件。原始参数按位置取值，锁目的地须有固定前缀和唯一名称。打包仅在复查清洁状态和原提交后发布。回收在目录到期、成功取得租约、确认标记归属并清点全部成员后才开始删除。发行启动器由同一来源生成参数分类、散列工具优先级、源类型和校验顺序。Git、JSON 解码、POSIX shell、操作系统的锁与重命名、SHA-256 和下载命令提供外部观察。原生用例与实际发行验证这些接口的调用及结果。

在实现 PR 中更新本产品能力的行为、验收条件和前置依赖。可在组织入口运行 `mise exec -- chrono-spec list distribution` 浏览本仓条款。[本产品规范](spec/catalog.zh-CN.json) · [SPEC 协议](https://github.com/chrono-harness/chrono-harness-main/blob/dev/spec/graph.md) 查询和验收绑定使用[英文原件](spec/catalog.json)。
