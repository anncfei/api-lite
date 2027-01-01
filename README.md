# ApiLite

ApiLite 是一个运行在 Windows 本地的轻量 API 调试工具（Postman 类），使用 **Rust + Tauri 2** 构建，安装包约 **9 MB**，安装后约 **23 MB**。界面为中文、深浅双主题，数据全部保存在本机。

![ApiLite 主界面](shots/ui-final.png)

## 功能

- **HTTP**：GET/POST/PUT/PATCH/DELETE/HEAD/OPTIONS；Query、Headers、Raw/JSON/XML/HTML、URL Encoded、Form Data、Binary、GraphQL 请求体；Basic/Bearer/API Key 认证（OAuth2 客户端凭证/授权码列为 v0.4）。
- **响应**：状态码/耗时/大小/HTTP 版本；Pretty/Raw/HTML 预览/Hex；响应头、Cookie、测试结果、重定向时间线；SSE 流式展示；下载临时文件；10 MB 展示上限（完整响应可保存）；UTF-8/GB18030 自动识别。
- **WebSocket**：连接/断开、子协议、握手 Header、文本/二进制帧、Ping/Pong、消息历史。
- **变量**：Global / Collection / Environment / Runtime 四级优先级，`{{var}}` 递归解析，动态变量（`$randomUUID`、`$timestamp` 等），secret 使用 Windows DPAPI 加密落库；脚本读写/删除按作用域持久化，无激活环境时降级为运行时变量并提示。
- **脚本**：QuickJS 沙箱，Pre-request / Tests，`pm` API 子集 + Chai 断言；1.5 秒超时、64 MB 内存上限，禁止网络与 `require`。
- **集合与历史**：集合/文件夹/请求树、环境管理、请求历史（上限 2000 条，默认脱敏，可切换仅元数据）、请求保存。
- **导入导出**：cURL（PowerShell/cmd/bash 续行）、HAR、Postman v2.1；导出 Postman 集合与 cURL。
- **代码生成**：cURL（bash/PowerShell）、JavaScript fetch、Python requests、Go net/http。
- **网络**：代理、TLS 校验开关、HTTP/2、重定向控制、超时、取消、Cookie 持久化。
- **桌面能力**：单实例、窗口状态记忆、开机自启、日志、备份/恢复、本地重置、更新检查与安装。
- **UI**：命令面板（Ctrl+K）、快捷键、集合/历史搜索、可拖拽布局、SSE/WS 面板、设置页；统一 Radix 下拉框、界面字体大小（小/标准/大/特大，默认大）。

## 技术栈

| 层 | 技术 |
| --- | --- |
| 桌面壳 | Tauri 2.13 |
| 后端 | Rust 1.94、reqwest 0.13、tokio-tungstenite 0.30、rusqlite 0.43、rquickjs 0.15、windows-sys DPAPI |
| 前端 | React 19、TypeScript 5.9、Vite 8、Tailwind CSS 4、Zustand、Radix UI、CodeMirror 6 |
| 打包 | NSIS（currentUser）、Tauri Updater + minisign |

## 环境要求

- Windows 10/11 x64。
- WebView2 Runtime（Windows 11 自带；Win10 缺失时安装包会引导下载）。
- 开发：Node.js ≥ 22、Rust 1.94 MSVC、Visual Studio 2022 Build Tools（VCTools workload）、NSIS 3.13。

本仓库不记录任何机器私有路径：工具链统一放在一个根目录下，构建脚本通过 `WORKSPACE` 环境变量定位它。下表用 `%WORKSPACE%` 指代该目录：

| 工具 | 路径/变量 |
| --- | --- |
| Rustup | `RUSTUP_HOME=%WORKSPACE%\rustup` |
| Cargo | `CARGO_HOME=%WORKSPACE%\cargo`，PATH 加 `%WORKSPACE%\cargo\bin` |
| MSVC | `%WORKSPACE%\vs2022-buildtools`（`vcvars64.bat` 由脚本注入） |
| NSIS | `NSIS_PATH=%WORKSPACE%\nsis` |
| npm cache | `%WORKSPACE%\npm-cache` |
| 更新私钥 | `%WORKSPACE%\tauri-keys\apilite.key` |

首次构建前设置环境变量（示例目录，换成你自己的工具链根目录）：

```powershell
setx WORKSPACE "C:\toolchain"
```

`scripts/with-msvc.ps1` 未检测到 `WORKSPACE` 时会直接报错，不会悄悄用某个默认路径。

> Windows SDK 仍可能位于 `C:\Program Files (x86)\Windows Kits\10`，这是 Visual Studio 共享路径无法完全控制的残留。

## 开发

```powershell
npm install
npm run dev          # Vite 1420 + Tauri 窗口
npm run typecheck
npm run test:web     # Vitest
npm run test:rust    # cargo test（脚本会注入 MSVC 环境）
```

`scripts/with-msvc.ps1` 负责：

1. 设置 `RUSTUP_HOME` / `CARGO_HOME` / `NSIS_PATH` / `TEMP`。
2. 调用 `%WORKSPACE%\vs2022-buildtools\VC\Auxiliary\Build\vcvars64.bat`。
3. 执行传入命令，避免 `link.exe` 不在 PATH 的问题。

## 构建与安装

```powershell
npm run build
# 产物：src-tauri/target/release/bundle/nsis/ApiLite_<version>_x64-setup.exe
# 更新签名：同名 .sig
```

安装包为 per-user 安装，无需管理员权限；卸载保留用户数据。安装目录由安装器选择（默认通常为 `%LOCALAPPDATA%\ApiLite`）。安装包未做 Windows Authenticode 签名，首次运行可能出现 SmartScreen 提示，选择“更多信息 → 仍要运行”。

### 当前交付

- 安装包：[GitHub Releases · v0.3.1](https://github.com/anncfei/api-lite/releases/tag/v0.3.1)（`ApiLite_0.3.1_x64-setup.exe`，9.35 MiB）；CLI 同页下载 `apilite-cli.exe`（Windows x64）
- 签名：发布页同名 `.sig` 文件（Tauri Updater 用）
- SHA-256：安装包 `11169C6F2D82FA1065637FE40427253A844AA386F5285D4EA23F35063BA4E147`；独立 CLI `F94CD6890FAB3C0AA0A4D384FFF8AC95C0476878F3C8BC2D4E0388EF64A62C64`（与 [v0.3.1 Release](https://github.com/anncfei/api-lite/releases/tag/v0.3.1) 的 `SHA256SUMS` 一致）。
- 已验证：0.1.2 → 0.2.0 应用内更新；0.2.1 → 0.2.2 安装与 v2→v3 数据库迁移；0.2.3–0.3.1 单元/E2E 回归与安装验收（见验证文档）。v0.3.1 最终安装包实机通过 16 条旧桌面链路与 6 组 Runner 验收，包括 JSON/JUnit/HTML 三目标写入、失败回滚、重复目标拒绝与最近运行刷新。
- 0.2.1 起更新源为 GitHub Release；0.2.0 的 endpoint 是占位地址，需手动安装一次 0.2.1，之后可自动更新。
- 0.2.0 重点：修复脚本响应 API、GraphQL、Content-Type、错误终态与加密乱码；客户端池化、SSE 分块解码、临时文件生命周期、集合 secret 加密与 v2 数据库迁移；测试增至 47 个。
- 0.2.2 重点：变量读写/删除按作用域持久化，历史默认脱敏并支持仅元数据，SQLite 访问异步化，错误路径单终态，预请求脚本可重建请求体，WebSocket 增加队列/消息上限；测试增至 65 个。
- 0.2.3 重点：脚本变量增量合并与 unset 语义、按发送时环境写回、错误脚本不落变量、历史脱敏补齐 URL/代理/脚本字段、迁移备份永不自动删除、WebSocket 入站 1000 条 / 8 MiB 限额与批量下发；测试增至 83 个。
- 0.2.4 重点：变量写回改为后端原子 delta 合并，历史脱敏补齐厂商别名，迁移前备份逐条二次确认删除，WebSocket 库层 4 MiB 限制与 1009 终态，前端按 UTF-8 实际字节计预算，搜索通配符转义；测试增至 97 个。
- 0.2.5 重点：secret 来源感知脱敏与独立安全快照，v3 历史 pending 迁移与敏感备份确认，query-auth/fragment 兼容，变量名校验与保存 revision 冲突检测，WebSocket 出站 8 MiB 累计预算与握手取消，事件字段 camelCase 修复；测试增至 138 个。
- 0.2.6 重点：secret 作用域优先级统一与短值/变体脱敏，scripts prelude 沙箱与 secret taint 加固，变量保存 revision/草稿合并，metadata 历史完全去 URL，恢复前自动一致快照与敏感备份后端确认，pending 历史写入阻断，HTTP 取消单终态，WebSocket 连接代次；测试增至 208 个（Rust 114、Web 82、E2E 12）。
- 0.2.7 重点：修复历史清空尚未确认就生效，原生 confirm/alert 全部迁移到应用内确认/通知；统一所有弹窗的层级、焦点锁定与关闭语义、尺寸/页脚/视觉规范，嵌套确认仅关闭最上层并恢复触发焦点；测试增至 212 个（Rust 114、Web 84、E2E 14）。
- 0.2.8 重点：确认框 300 ms 冷却与重复点击去重（重要备份二次确认防穿透），弹窗打开时禁用全局快捷键并禁止命令面板抢占栈顶，`Modal` 焦点恢复兜底，破坏性操作 in-flight 去重与 store 单飞；测试增至 224 个（Rust 114、Web 95、E2E 15）。
- 0.2.9 重点：`dialogStack` 动态 z-index 与栈顶焦点恢复（嵌套确认回到父弹窗内触发按钮），弹窗入口互斥，弹窗内白名单快捷键仍阻止默认行为，单飞动作返回成功/失败/跳过且备份恢复/删除/重置全局互斥，UI 仅成功时清理本地状态；测试增至 241 个（Rust 114、Web 112、E2E 15）。
- 0.2.10 重点：修复命令面板打开设置/环境变量/导入的三条命令被弹窗栈守卫静默丢弃的回归（先执行动作再关闭面板）；`Modal` 首帧即取当前栈深对应 z-index，`[data-autofocus]` 不可用时回退首个有效可聚焦控件；纠正弹窗 z 基准与守卫范围文档；测试增至 251 个（Rust 114、Web 121、E2E 16）。

## 更新发布

```powershell
# 1. 修改 package.json / src-tauri/Cargo.toml / src-tauri/tauri.conf.json 版本号与 CHANGELOG.md
# 2. 构建并生成 GitHub Release 版 feed
npm run release
# 3. 创建 tag 与 Release，上传安装包、.sig、apilite-cli.exe、latest.json、SHA256SUMS
```

`npm run release -SkipBuild` 可只处理已有安装包。`latest.json` 默认使用 `https://github.com/anncfei/api-lite/releases/download/v<version>/` 作为安装包 URL；`APILITE_REPO` 可覆盖仓库名。本地更新测试设置 `APILITE_UPDATE_BASE_URL=http://127.0.0.1:5900`，并配合 `tauri.test.conf.json` 使用。生产构建要求 `tauri.conf.json` 的 endpoint 与固定 GitHub 地址一致。

详细说明见 [docs/updates.md](docs/updates.md)。

## 命令行 Runner

`apilite-cli` 随 v0.3.1 GitHub Release 作为独立的 Windows x64 可执行文件发布，**不内嵌在桌面安装包中**；也可以从源码构建：

```powershell
cargo build --manifest-path src-tauri/Cargo.toml --bin apilite-cli
.\src-tauri\target\debug\apilite-cli.exe run --workspace snapshot.json --collection <collectionId> --json report.json --junit report.xml --html report.html
```

`--workspace` 接受 Rust 内核的 `WorkspaceSnapshot` JSON 文件或 `-`（stdin），不是 Postman 导出文件。可用 `--environment`、可重复的 `--request`、`--iterations`、`--failure-policy`、`--max-attempts`、`--delay-ms`、`--run-timeout-ms`、`--capture`、`--preview-bytes`、`--var KEY=VALUE`、`--inherit-process-env`、`--summary-only` 控制运行和输出；完整选项以 `apilite-cli run --help` 为准。退出码沿用 0 通过、1 断言/请求失败、2 用法/加载/配置错误、3 取消、4 内部/报告写入失败，优先级以 [ADR-0005](docs/decisions/runner.md) 为准。

stdout 只输出有界的脱敏用例状态和汇总，不输出响应正文、请求头或脚本源码；`--json` / `--junit` / `--html` 写脱敏报告，三种目标必须互不相同（Windows 大小写、斜杠/反斜杠与 `.`/`..` 词法等价别名在 CLI 参数阶段、Runner 开始前和最终报告写盘边界均被拒绝）。HTML 为无脚本/外链的自包含只读摘要，只呈现与 JSON 报告相同的既有脱敏字段（不含响应预览），并受 16 MiB 报告上限约束。默认不继承进程环境变量、不读取系统代理/Cookie/凭据、不跟随重定向、不持久化脚本变量；`--inherit-process-env` 是显式 opt-in。

桌面端提供按需加载的 Runner 对话框，命令 `runner_start` / `runner_poll` / `runner_cancel` / `runner_history` 复用共享内核与有界进度，进程内同一时间最多一个运行，忙时返回 `runner_busy`，取消只设置协作令牌，终态后替换运行会使旧 `runId` 失效，worker panic 收敛为稳定失败。窗口关闭与进程退出会请求取消在途运行。从命令面板打开“运行集合”或“Runner 批量运行”后，可按集合、环境、已保存请求、迭代、失败策略、最大尝试、重试间隔、超时和捕获策略发起运行，查看进度、取消与终态结果；并发固定为 1。可通过原生保存对话框为本轮运行选择 JSON/JUnit/HTML 报告目标，三个目标必须互不相同；报告在终态前提交，写失败会以 `reportCommitted=false`、`status=error`/退出码 4 明确展示且不替换任何原有目标；弹窗底部展示当前进程最近 50 条运行摘要。HTML 是自包含的只读摘要（无脚本/外链，只含既有脱敏字段与响应摘要，不含响应预览），不是在线查看服务。**结果正文与最近摘要仅保存在当前进程内存，不写数据库、跨进程历史或脚本变量；** `persistScriptWrites` 持久化仍未接入。文件上传/multipart/二进制/GraphQL body 与 OAuth2 等请求构造仍显式拒绝。

## 数据与日志

| 内容 | 路径 |
| --- | --- |
| 数据库 | `%APPDATA%\ApiLite\apilite.db`（开发为 `ApiLite-dev`） |
| 备份 | `%APPDATA%\ApiLite\backups\` |
| Cookie | `%APPDATA%\ApiLite\cookies.json` |
| 日志 | `%APPDATA%\ApiLite\logs\` |
| 响应临时文件 | `%APPDATA%\ApiLite\temp\` |

应用内更新会在下载安装前自动 `VACUUM INTO` 备份数据库，备份失败会中止安装；从 GitHub Releases 手动下载安装包升级不会自动备份，请先在设置页手动备份。设置页可手动备份/恢复/打开目录；恢复前会自动生成 `pre-restore-*` 安全快照。

## 测试

```powershell
npm run test:web       # 136 个前端单测（request/variables/store/actions/curl/codegen/隐私/历史展示/弹窗/快捷键/命令面板/Runner 契约夹具/工作区投影/Runner 对话框）
npm run test:rust      # 127 个 Rust 单测 + 15 个 Runner 内核契约 + 7 个 CLI 契约 + 6 个请求构造契约 + 17 个报告/进度契约 + 7 个 Runner 服务契约集成测试（HTTP/WS/脚本/DPAPI/存储迁移/脱敏/路径/备份/内核/请求构造/报告/CLI/服务适配器）
# 另开一个带 CDP 的 app：
#   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9222'; npm run dev
#   若当前 WebView2 忽略该变量，可临时在 src-tauri/tauri.conf.json 的 main 窗口加入
#   "additionalBrowserArgs": "--remote-debugging-port=9222"，跑完 E2E 后务必还原配置。
npm run test:e2e       # 连接 9222，自动启动随机端口的 HTTP/WS echo 服务
npm run test:e2e:runner # 连接 9222，验收已安装应用的 Runner UI、真实 JSON/JUnit/HTML 报告写出与最近运行
```

E2E 脚本 `tests/e2e/smoke.mjs` 会启动随机端口的 HTTP/WS echo 服务，通过 CDP 操作真实窗口，覆盖 HTTP、SSE 流式、取消请求、WebSocket 收发、环境变量持久化与保存无冲突/校验、URL 与 metadata 历史脱敏、备份创建、弹窗快捷键守卫、嵌套弹窗层级/焦点恢复、命令面板打开设置/环境变量/导入与历史清空确认共 16 条链路。

## 已知限制

- **更新为完整安装包**：Tauri Updater 不做 blockmap/字节级差分；当前安装包约 9.3 MB，升级会下载完整包。若需要字节级增量，需额外的自定义补丁/替换进程方案（未实现）。
- 未签名安装包会触发 SmartScreen；生产发布建议配置 Authenticode。
- 仅 Windows x64。
- 脚本支持 `pm` 常用子集，不支持 `pm.sendRequest`、动态脚本、外部 npm 包。
- Postman 导入覆盖 v2.1 常用字段；OAuth2 客户端凭证/授权码、证书、HTTP/3 尚未实现。v0.3.1 已发布共享 Rust Runner 内核、`apilite-cli run`、Tauri Runner 命令与按需加载 Runner 对话框，支持脚本断言、重试/失败/取消/超时、`pm.execution.setNextRequest`、delay/time budget、`none`/`raw`/`json`/`xml`/`html`/`urlencoded` body、`none`/`basic`/`bearer`/`apikey` 认证、Cookie 合并、动态变量与脱敏、JSON/JUnit/HTML 报告（含写失败退出码 4、三目标互异校验与全量回滚）、有界进度及进程内最近运行。HTML 为无脚本、无外链的自包含只读摘要，使用内联样式与严格 CSP，只复用既有脱敏/截断字段，不含响应预览，受 16 MiB 上限约束。CLI 只接受 `WorkspaceSnapshot` JSON 并作为独立资产发布；Runner 结果正文与最近摘要仅存当前进程内存。文件上传/表单多部分/二进制/GraphQL body、OAuth2、证书、跨进程历史与在线报告查看不支持；`persistScriptWrites` 持久化仍拒绝。
- 更新源为静态 `latest.json`；不支持灰度/分渠道，需动态服务器才能实现。

## 目录

```
src/                     React 前端
  components/            界面组件
  lib/                   请求构建、导入导出、代码生成、IPC
  store.ts               Zustand 状态
src-tauri/               Rust 后端
  src/                   HTTP/WS/脚本/DB/命令
  tauri.conf.json        应用与打包配置
  tauri.test.conf.json   本地更新测试覆盖
scripts/                 开发/构建/发布/更新服务
tests/e2e/               真实窗口 E2E
tests/fixtures/runner/    v0.3.0 执行契约夹具；18 个场景全部启用：VAR-01、ASSERT-01/02、ERR-01–03、FLOW-01–04、CONFIG-01–04、REPORT-01–04
docs/                    更新与架构说明
shots/                   README 主界面截图（其余为 E2E 运行产物，不入库）
```
