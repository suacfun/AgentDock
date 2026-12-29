# AgentDock

**一个入口，管理你所有的 AI 智能体。**

一个开源、本地优先、跨平台的 AI 智能体技能、MCP 服务、配置文件与开发环境统一管理工具。

[English](README.md)

![AgentDock 总览](docs/assets/agentdock-overview.png)

![AgentDock Skills 页面](docs/assets/agentdock-skills.png)

![AgentDock GitHub 仓库搜索](docs/assets/agentdock-discover.png)

![AgentDock 多智能体任务](docs/assets/agentdock-tasks.png)

> **状态：v0.1.0 发布候选版。** 首个 GitHub 预发布版本： [v0.1.0-rc.1](https://github.com/suacfun/AgentDock/releases/tag/v0.1.0-rc.1)。`AgentDock` 是暂定名称，已存在明显命名冲突；详见[名称与发布门槛](#名称与发布门槛)。当前构建未签名，且尚未发布 LICENSE 文件。不需要账号、云服务、遥测或收费 API。

## 为什么需要 AgentDock

Codex、Claude Code、Cursor 等 AI Agent 各自维护配置、Skills 目录与 MCP 约定。AgentDock 提供一个本地优先的统一入口：查看本机真实安装与配置状态，导入一次 Skill 后分发到兼容 Agent，检查与修改 MCP 配置，并定位连接失败原因。

核心差异是**安全变更管理**：

- 所有写入都走 **Plan → 差异预览 → Execute**。
- 计划绑定读取时的文件哈希，15 分钟后过期。
- 执行前再次校验哈希，自动备份，写入同目录临时文件，读回校验，失败时回滚。
- Skill 以完整目录保存在按内容哈希寻址的本地资源库中，再通过复制分发到各 Agent 的独立目录。
- MCP 诊断会明确区分命令不存在、网络/TLS、认证、初始化超时、协议错误等情况，不显示虚假的“在线”状态。

## 已实现功能（v0.1.0 候选版）

| 模块 | 实际实现 |
| --- | --- |
| Agents | Codex、Claude Code、Cursor、Gemini CLI、OpenCode 适配器；CLI/桌面应用证据、带超时的版本探测、真实配置与 Skills 路径、能力声明、自定义绝对路径 |
| Skills | 完整 `SKILL.md` 目录解析；本地目录、ZIP、公开 GitHub 仓库/子目录导入；多 Skill 发现；保留未知字段的元数据；内容哈希；复制型本地资源库；按资源库与可选本地候选目录只读校验受管副本 |
| 发现 | 按关键词搜索公开 GitHub 仓库（`/search/repositories`），支持排序、分页、星标/复刻/许可证/主题，支持 `GITHUB_TOKEN`；选中的仓库进入同一套 SKILL.md 检查、安全扫描、计划和安装流程 |
| 多智能体任务 | 把一个总目标拆成最多 8 个任务，每个任务绑定领域和本地 AI CLI，在独立工作线程中并发执行，实时读取脱敏后的 stdout/stderr，支持单任务时限、停止单个任务或整组、查看状态/耗时/退出码/会话历史、快速模板，并复制或下载 Markdown 运行报告 |
| 调度主管 | 配置 OpenAI 兼容、Anthropic 或 Gemini API 调度员，把一个目标分析为 1–8 个任务，按领域分配给本机可用 Agent，审核/编辑计划后交给任务执行器并发运行并实时监控；请求中的 API Key 不写入磁盘 |
| 更新 / 完整性校验 | 只读比较受管 Skill 副本、内容寻址资源库和可选本地候选目录，预览新增/修改/删除文件；不自动抓取上游或应用更新 |
| 安装 / 分发 / 卸载 | 计划预览、冲突检测、自动备份、回滚；从资源库跨 Agent 分发；基于受管收据卸载；外部修改过的 Skill 停止自动卸载 |
| 安全 | ZIP 路径穿越/符号链接/大小限制；路径校验；含文件与行号证据的静态脚本规则；明确扫描限制；严重路径/归档问题阻止安装 |
| MCP | 读取真实 JSON/JSONC/TOML；各 Agent 独立格式转换；粘贴配置解析预览并保留未知字段；计划式新增/移除；通过 `rmcp 3.17` 测试 stdio 与 Streamable HTTP；发现 tools/resources/prompts；测试期间不调用工具 |
| 备份 | 事务自动备份、手动配置快照、恢复差异预览、恢复前自动快照、恢复、删除 |
| 诊断 | Git、Node.js、npm、npx、pnpm、Python、pip、uv、uvx、Docker、Bun、PowerShell；不自动安装软件 |
| 界面 | 紧凑桌面布局、深浅色/跟随系统、简体中文/英文、命令面板、搜索、全局通知、对话框、任务提示条、原生文件/目录选择器、路由级懒加载、空/错误/加载状态 |
| CLI | `agentdock` 二进制与桌面端共享同一套 Rust 服务 |

### 本版本明确未实现

- 自动更新、账号系统、遥测、社区市场浏览、下载量/评分/认证徽章。
- 从上游检查并应用 Skill 更新或回退、通用符号链接/硬链接同步、Codex 之外的通用原生禁用开关。
- 旧版独立 MCP HTTP+SSE、WebSocket 测试、私有 GitHub 凭据流程、MCP OAuth 登录、工具调用测试。
- 备份加密、代码签名或公证。
- 多智能体运行记录持久化；任务取消和时限已实现，但运行记录只保存在当前应用会话的内存中，重启后清空。任务使用各自本地 CLI 的登录、额度和权限规则。
- 在当前 Windows 开发机上未实际运行验证 macOS/Linux（已配置 CI 构建/测试，不宣称本地通过）。

“更新”页面是只读校验和比较工具：检查受管 Skill 副本与内容寻址资源库、可选本地候选目录之间的差异，并显示逐文件变更。它不会自动抓取上游仓库或应用更新。“发现”页面已实现公开 GitHub 仓库关键词搜索，选中的仓库会先检查 `SKILL.md`，再进入正常的计划和安装流程。

## 截图

总览和技能页截图取自 v0.1.0 候选版 Windows 桌面应用（通过 WebView2 截取），使用隔离的演示 HOME（3 个已配置 Agent、1 个已安装 Skill、2 个 MCP 服务、1 条信息级安全发现、1 个备份）。发现页截图展示运行中的公开 GitHub 仓库搜索结果。任务页截图展示本机真实的 CLI 可用状态：Claude Code 可用，Codex 与 `cursor-agent` 显示为不可用，而不是模拟为可用。画面均来自真实后端数据，不是写死在界面里的展示数据，也没有填充统计。

## 本机验证结果

环境：Windows 11 x64、Node 22.14.0、pnpm 10.23.0、Rust 1.101.0、WebView2、MSVC Build Tools；日期 2026-12-27。

- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`：通过。
- `cargo test --workspace --all-targets`：60 个测试通过（core、config、security、backup、storage、adapters、app facade、Skills、MCP、任务执行器等）。
- `pnpm typecheck`、`pnpm lint`、`pnpm test`：通过；5 个文件共 10 个 Vitest 测试，含中英文标签一致性、i18n key 完整性和摘要/枚举本地化检查。
- 2026-12-29 维护批次：Rust `84 passed`，前端 8 个 Vitest 文件共 `27 passed`；`cargo fmt`、Clippy `-D warnings`、严格 TypeScript 和 ESLint 通过。这些工作树改动尚未包含在 `v0.1.0-rc.1` 标签中。
- GitHub 仓库搜索已通过 CLI 对公开 Search API 实测（查询 `claude skill`，按星标排序）；运行中的“发现”页面可打开搜索结果，并把 GitHub URL 预填到技能安装流程。
- 多智能体任务执行器已用隔离 fixture 验证：两个任务通过共享屏障证明并发启动、均成功完成、只读权限参数正确传递，CLI 非零退出会被记录为失败任务。当前机器有 Claude Code CLI，但没有 Codex、`cursor-agent`、Gemini CLI 或 OpenCode CLI，这些执行器在界面中显示为不可用，而不是伪造可用状态。
- 已在实际运行中的桌面应用内验证双语切换：设置 → 界面语言从中文切换到 English，再切回中文，导航与页面标题均正确更新。
- 已修复启动时数据目录权限问题：在未设置 `AGENTDOCK_HOME` 的正常环境下验证，窗口标题为 `AgentDock`，WebView2 页面成功加载。
- `pnpm build` 与 `pnpm --filter @agentdock/desktop tauri:build -- --bundles nsis`：通过，已产出 NSIS 安装包。
- 真实公开 GitHub 来源检查/安装：验证 `openai/skills`（commit `49f948faa9258a0c61caceaf225e179651397431`）中的 `define-goal`。
- release CLI 在临时 HOME 中完成本地 Skill 安装 → 分发到 Claude Code/Cursor → 移除 Cursor 副本 → 备份列表；隔离环境中 MCP 列表为 0，未读写真实用户配置。
- `pnpm audit --prod --audit-level high`：当日未发现已知漏洞。
- `cargo audit`（cargo-audit 0.23.0，519 个 crate 依赖）：未发现已知漏洞；有 2 条“依赖不再维护”警告（`chrono` RUSTSEC-2026-0543、`unsafe-libyaml` RUSTSEC-2024-0449）。
- 本地会话未运行 GitHub CI，也未在 macOS/Linux 原生环境运行应用。

## 下载 / 安装

首个 GitHub 预发布版本为 [v0.1.0-rc.1](https://github.com/suacfun/AgentDock/releases/tag/v0.1.0-rc.1)，提供 Windows x64 NSIS 安装包、Windows CLI 和 `SHA256SUMS.txt`。当前尚未提交的维护新增功能（任务取消/报告/模板、副本校验、原生选择器）尚未包含在该标签和安装包中。

由本代码树生成的候选产物也保留在本地：

- 候选发布目录：`artifacts/v0.1.0-candidate/`（安装包、CLI、README、`SHA256SUMS.txt`）
- Windows NSIS 安装包：`artifacts/v0.1.0-candidate/AgentDock_0.1.0_x64-setup.exe`
- Windows CLI：`artifacts/v0.1.0-candidate/agentdock.exe`
- macOS/Linux 安装包：在对应平台通过 Tauri 构建（参见 `.github/workflows/ci.yml`）。

**未签名构建：** 未配置代码签名证书或 Apple 公证。Windows SmartScreen 或 macOS Gatekeeper 可能对未签名构建给出警告；发布说明会如实标注，不宣称已签名。

从源码构建：

```bash
# 前置：Node.js 22.14+、pnpm 10+、Rust stable (1.92+)、Tauri 平台依赖
pnpm install
pnpm typecheck
pnpm lint
pnpm test
pnpm --filter @agentdock/desktop tauri:build -- --bundles nsis   # Windows
# macOS/Linux 使用对应的 Tauri bundle
```

Linux 需先安装 Tauri 依赖（WebKitGTK 4.1、GTK 3、librsvg、patchelf）；Windows 需要 MSVC Build Tools 和 WebView2 Runtime；macOS 需要 Xcode 命令行工具。

## 快速开始

1. 启动 AgentDock。
2. 可在 **Settings** 选择工作区目录（项目级 Skills/MCP 只扫描所选目录，不扫描整个磁盘）。
3. 打开 **Agents** 查看 Codex、Claude Code、Cursor、Gemini CLI、OpenCode 的真实检测证据与能力。
4. 打开 **Skills**，从本地目录、ZIP 或公开 GitHub 仓库导入。检查候选元数据，选择目标 Agent 与范围，查看计划/差异后应用。安装前会执行扫描；严重路径/归档问题会阻止安装。
5. 打开 **MCP Servers**，粘贴 JSON/TOML 配置，检查脱敏预览，选择目标 Agent，查看计划，再测试绑定。测试只执行只读发现请求，不调用工具。
6. 打开 **调度主管**，选择 API 提供商和模型，描述目标，审核生成的任务计划，然后分派给本地 Agent 并监控运行。API Key 可通过环境变量提供，也可仅为本次请求输入。
7. 使用 **Security**、**Diagnostics**、**Backups**、**Logs** 查看证据、环境状态、快照与操作历史。

## 调度主管的 AI API

**调度主管**页面可以使用 API 提供商分析用户目标并生成本地 Agent 任务。提供商凭据不会写入 SQLite 或日志。

- OpenAI 兼容：设置 `OPENAI_API_KEY`（可选 `OPENAI_BASE_URL`，默认 `https://api.openai.com/v1`）。
- Anthropic：设置 `ANTHROPIC_API_KEY`（可选 `ANTHROPIC_BASE_URL`，默认 `https://api.anthropic.com`）。
- Gemini：设置 `GEMINI_API_KEY` 或 `GOOGLE_API_KEY`（可选 `GEMINI_BASE_URL`，默认 `https://generativelanguage.googleapis.com`）。

也可以直接在调度主管页面输入 API Key、模型和可选 Base URL。Key 只用于该次规划请求，不会持久化。调度员生成的是可审核的计划；分派给本地 Agent 需要明确点击，随后在同一页面监控运行结果。

### 数据目录与启动回退（Windows）

Tauri/WebView2 运行时数据保存在 `AgentDock.exe` 旁的 `app-data\local-data`。AgentDock 自身数据默认位于 `%APPDATA%\AgentDock`；如果该目录因权限问题无法创建，桌面端和 CLI 会自动回退到可执行文件旁的 `app-data\agentdock`。当前实际使用目录可在 **关于** 页面查看。

## CLI

```bash
agentdock agents list
agentdock agents detect
agentdock skills list
agentdock skills inspect ./my-skill
agentdock skills install ./my-skill --agent codex --yes
agentdock skills distribute my-skill --agent claude-code,cursor --yes
agentdock skills remove my-skill --agent codex --yes
agentdock skills scan ./my-skill
agentdock mcp list
agentdock mcp import ./mcp.json --agent codex --yes
agentdock mcp test my-server --agent codex
agentdock mcp inspect my-server
agentdock doctor
agentdock backup list
agentdock backup create
agentdock backup restore <backup-id> --yes
```

全局参数：`--json`、`--verbose`、`--dry-run`。修改类命令会先输出计划，并在非交互或 JSON 模式下要求 `--yes`。测试/预览类命令不写入配置。`skills update` 在当前版本会明确返回“未实现”。

## 支持的 Agent

| Agent | 全局 Skills | 项目 Skills | MCP stdio | MCP Streamable HTTP | 说明 |
| --- | --- | --- | --- | --- | --- |
| OpenAI Codex | `~/.agents/skills` | `<workspace>/.agents/skills` | 支持 | 支持 | 用户配置 `$CODEX_HOME/config.toml` 或 `~/.codex/config.toml`；项目 `.codex/config.toml` 仅在可信项目加载 |
| Claude Code | `~/.claude/skills` | `<workspace>/.claude/skills` | 支持 | 支持 | 支持 `CLAUDE_CONFIG_DIR`；用户 MCP 在 `.claude.json`；项目 `.mcp.json`；local scope 只读 |
| Cursor | `~/.cursor/skills` | `<workspace>/.cursor/skills` | 支持 | 支持 | `.cursor/mcp.json`；兼容发现目录只读；Cursor-only 安装不写入共享的 `~/.agents/skills` |
| Gemini CLI | `~/.gemini/skills` | `<workspace>/.gemini/skills` | 支持 | 支持（并支持旧版 SSE） | `~/.gemini/settings.json` 和项目 `.gemini/settings.json`；顶层 `mcpServers` 使用 `command`、`httpUrl` 或 `url`；`.agents/skills` 只读发现 |
| OpenCode | `~/.config/opencode/skills` | `<workspace>/.opencode/skills` | 支持 | 支持 | 全局/项目 `opencode.json(c)`；V2 `mcp.servers` 使用 `local`/`remote` 条目；`.claude/skills` 和 `.agents/skills` 只读发现 |

路径来源与验证日期见 [docs/adapters/](docs/adapters/)。上游规范可能变化；每个适配器都记录来源与未支持范围。

## 安全与隐私

- 本地优先：无账号、无遥测、无云同步、无必需网络。
- 仅在用户主动导入 GitHub 来源、测试远程 MCP、调用本地 Agent CLI 或使用可选的调度主管 API 时联网。
- 扫描、安装、更新、卸载过程中不执行 Skill 脚本。
- MCP 测试只在用户明确操作后启动/连接，且不调用工具。
- 敏感值不会写入 SQLite 或日志；MCP 预览/列表会遮挡 env/header 值。调度主管的 API Key 可来自环境变量，或仅为一次请求输入；AgentDock 不持久化请求 Key。调度主管会把用户目标和规划提示词发送给所选 API 提供商。
- **静态扫描不是杀毒软件，不能证明资源绝对安全。** 报告给出命中文件/行号、证据及覆盖限制。
- 备份可能包含敏感配置；请保护本机 OS 账号并启用磁盘加密。本版本未实现备份加密。

详见 [SECURITY.md](SECURITY.md) 与 [docs/architecture/security-model.md](docs/architecture/security-model.md)。

## 架构

```
React UI (apps/desktop) → Tauri commands → 共享 Rust 服务
                                            ├─ agentdock-core / adapters
                                            ├─ agentdock-skills / security / config
                                            ├─ agentdock-mcp
                                            └─ agentdock-backup / storage
agentdock CLI ───────────────────────────────────────┘
```

- 核心业务规则都在 Rust crate 中，React/Tauri 不重复实现安装、卸载、备份或配置修改逻辑。
- SQLite 只存元数据、收据、扫描发现、设置与操作历史。
- 待执行计划及载荷留在后端，前端只拿预览。
- Tauri 仅启用 `core:default` capability，没有 shell、文件系统、HTTP 或进程插件权限。
- 详见 [docs/architecture/overview.md](docs/architecture/overview.md)。

## 开发

```bash
# 前端
pnpm install
pnpm typecheck
pnpm lint
pnpm test
pnpm build

# Rust
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets

# 桌面开发
pnpm dev
```

- [任务清单与验证状态](docs/development/task-list.md)
- [Phase 0 调研](docs/research/phase-0.md)
- [路线图](ROADMAP.md)
- [贡献指南](CONTRIBUTING.md)
- [行为准则](CODE_OF_CONDUCT.md)

## 名称与发布门槛

`AgentDock` **不是无冲突的公开名称**。2026-12-27 检索时，GitHub 上已存在多个同名仓库，包括活跃的 `uvwt/agentdock` 与 `AgentDock/AgentDock`；npm 和 PyPI 也有 `agentdock` 包。项目所有者已明确要求以当前工作名称创建这次首个 GitHub 预发布版本和 Windows 安装包。后续以同名发布包名、域名或新版本前，仍需先改名或确认名称可用。

许可证：计划采用 **Apache-2.0**，尚待所有者明确确认。尚未发布 `LICENSE` 文件。不要把依赖许可证或本 README 当作最终许可证授予。

发布检查项和已知限制持续记录在 [docs/development/task-list.md](docs/development/task-list.md)。
