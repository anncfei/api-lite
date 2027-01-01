# v0.3.2 / v0.3.1 / v0.3.0 / v0.2.10 / v0.2.9 / v0.2.8 / v0.2.7 / v0.2.6 / v0.2.5 / v0.2.4 / v0.2.3 / v0.2.2 / v0.2.1 / v0.2.0 验证记录

日期：2026-12-16
环境：Windows 11 x64、WebView2 159、Rust 1.94.0、Tauri 2.13.0

## 正式版本：v0.3.2 Windows 报告目标等价路径统一校验

日期：2027-01-02（Asia/Shanghai）

状态：**已发布**。PR #28 合并提交 `0ebc69dd97667feee17a29831d30b4af187b324d`，PR CI run `53171178739` / job `164653468387` 全绿（8m28s）；annotated tag `v0.3.2`（tag 对象 `244a683d29c5eb04ffaa0cd65123c8a1100db031`）指向该提交。tag 后最终构建、静默安装、旧桌面与 Runner E2E、GitHub Release 上传及公开资产核对均已完成；Release 非草稿、非预发布。

| 项目 | 结果 |
| --- | --- |
| 交付范围 | 共享 `report::report_path_key` 在父目录存在时 canonicalize 父目录，再归一 Windows 分隔符、大小写及 `.`/`..` 词法别名；CLI `--json`/`--junit`/`--html` 在加载工作区与执行前拒绝等价目标，桌面服务开始前拒绝且不占用运行，最终报告写盘边界仍不覆盖同一目标 |
| 缺陷复现与修复证据 | 修复前两个新回归测试真实失败：报告写盘返回 `Ok(())` 并写坏同一别名目标；CLI 以退出码 1 尝试网络请求而不是退出码 2 参数拒绝。修复后报告与 CLI 回归通过；最多只覆盖路径词法/父目录别名，不解析硬链接或已存在文件的其它名称 |
| 自动化门禁 | `npm run verify` exit 0：Web **136/136**（19 文件）；Rust **179**（127 单测 + 15 内核 + 7 CLI + 6 请求构造 + 17 报告/进度 + 7 服务），合计 **315**；TypeScript 与 Vite 生产构建通过；`cargo fmt --check` 通过；`RUSTFLAGS=-Dwarnings` 下 `cargo clippy --all-targets` 通过；`git diff --check` 通过 |
| 新增覆盖 | `runner_report_contract.rs` 新增大小写与 `./` 别名的写盘拒绝并保持原目标/目录不变；`cli_contract.rs` 新增大小写与 `/./` 别名在不可达网络请求前返回 `INVALID_ARGUMENT`/退出码 2、无文件残留；服务原有等价别名测试继续通过 |
| 实机验收 | 最终安装包静默安装 exit 0，`D:\softs\ApiLite\apilite.exe` 的 `ProductVersion`/`FileVersion` 均为 0.3.2（23,638,528 B，SHA-256 `DFA82205279848BC04CDA2D6D6EB1B515A1477B97609A3F977E9339CAB1876DB`）；已安装应用上 `npm run test:e2e`（`E2E_OK`，16 条旧桌面链路）与 `npm run test:e2e:runner`（`RUNNER_E2E_OK`，6 组）通过：Runner 真实通过/断言失败/取消、Tauri JSON/JUnit/HTML 三目标写入、哨兵无泄漏、报告写失败恢复旧目标、重复目标前置拒绝与最近运行刷新 |
| 最终发布产物 | `ApiLite_0.3.2_x64-setup.exe`：**9,807,561 B（9.35 MiB）**，SHA-256 `14AFF316DE0583791FB018D1FEF3A4290F4E5089A8568ED4133B4D3F68BACCA6`；`.sig` 436 B，SHA-256 `172031E20A2E2E68127C52DA355FAB59D2C0641ED41A6B113DD20B93DEFD9E12`；`apilite-cli.exe`：**8,987,648 B**，SHA-256 `BD321DAE2D711CBCBC83B4109AADB7194CA6F512E38715A191CEBB9312FB60D6`；`latest.json` 2,127 B，SHA-256 `662B1731474442B6A8CEFD01F56456FBA21F3D3C7FF05C73644DB4A7D2C22192`；`SHA256SUMS` 178 B |
| Release 与公开核对 | [GitHub Release v0.3.2](https://github.com/anncfei/api-lite/releases/tag/v0.3.2) 非草稿/非预发布，5 个资产均 `uploaded`；从 GitHub Release 重新下载安装包、签名、CLI、`latest.json` 与 `SHA256SUMS`，五者 SHA-256 与本地最终产物一致；公开 `latest.json` 为 `version=0.3.2`（`pub_date=2027-01-01T17:22:16Z`），GitHub 资产 digest 与最终构建一致。前述 16 条旧桌面 E2E + 6 组 Runner E2E 均在**最终**安装包上执行 |
| 边界 | 不新增依赖、不改数据库 schema、Runner 执行/报告格式或签名/发布配置；不实现硬链接/文件 ID 等价检测 |

## 正式版本：v0.3.1 HTML 报告、CLI --html 与三分支报告提交

日期：2027-01-01（Asia/Shanghai）

状态：**已发布**。PR #26 合并提交 `3400b744e8384ffed8eb2f5f6be08f76116cb182`，PR CI run `53007317613` / job `164128205171` 全绿（8m43s）；annotated tag `v0.3.1`（tag 对象 `6941c9659141883977909f2a6e23c9a6a90ca210`）指向该提交。tag 后最终构建、静默安装、旧桌面与 Runner E2E、GitHub Release 上传及公开资产核对均已完成；Release 非草稿、非预发布。

| 项目 | 结果 |
| --- | --- |
| 交付范围 | 同一内核报告新增自包含只读 HTML；`apilite-cli run --html`、桌面 Runner 第三保存目标与 `runner_start` 的 `reports.htmlPath`；JSON/JUnit/HTML 目标在运行/传输前互异校验，沿用全部暂存—切换—失败回滚—终态前提交边界 |
| 安全边界 | HTML 无脚本/外链/图片/iframe，CSP 限制为内联样式、`base-uri`/`form-action` 禁用，响应头不记录 referrer；全部动态字段 HTML 转义并剔除非法控制字符；CSS class 仅来自闭集；只复用既有 JSON 报告中脱敏/截断后的字段和响应状态/字节/SHA-256，不输出响应预览、请求头/请求体、脚本文本或原始错误；16 MiB 上限 |
| 自动化门禁 | `npm run verify` exit 0：TypeScript 通过；Web **136/136**（19 文件）；Rust 127 单测 + 15 内核 + 6 CLI + 6 请求构造 + 16 报告/进度 + 7 服务 = **177**，合计 **313**；Vite 生产构建成功；`cargo fmt --check` 与 `cargo clippy --all-targets`（`RUSTFLAGS=-Dwarnings`）通过；`git diff --check` 通过 |
| 新增/调整覆盖 | 报告契约覆盖 HTML 转义、无脚本/外链、CSP、响应预览与哨兵不泄漏、超限拒绝、JSON/JUnit/HTML 多目标回滚、路径等价重复拒绝；CLI 契约真实二进制传 `--html` 覆盖通过/失败、HTML 内容与脱敏扫描；服务契约覆盖三目标提交、路径校验和同一 run 的 `htmlPath`；组件测试覆盖 HTML 保存与重复目标阻断；安装包 E2E 扩展三目标写入、失败回滚与重复目标拒绝 |
| 实机验收 | 最终安装包静默安装 exit 0，`D:\softs\ApiLite\apilite.exe` 的 `ProductVersion`/`FileVersion` 均为 0.3.1（23,683,072 B）；已安装应用上 `npm run test:e2e`（`E2E_OK`，16 条旧桌面链路）与 `npm run test:e2e:runner`（`RUNNER_E2E_OK`，6 组）通过：Runner 真实通过/断言失败/取消、Tauri JSON/JUnit/HTML 三目标写入、哨兵无泄漏、报告写失败恢复旧目标、重复目标前置拒绝与最近运行刷新 |
| 最终发布产物 | `ApiLite_0.3.1_x64-setup.exe`：**9,807,857 B（9.35 MiB）**，SHA-256 `11169C6F2D82FA1065637FE40427253A844AA386F5285D4EA23F35063BA4E147`；`.sig` 436 B，SHA-256 `47469012881ACAF20F941296157DD46A19EF4C4CED590AD42EBA6C871B801344`；`apilite-cli.exe`：**8,971,264 B**，SHA-256 `F94CD6890FAB3C0AA0A4D384FFF8AC95C0476878F3C8BC2D4E0388EF64A62C64`；`latest.json` 879 B；`SHA256SUMS` 178 B |
| Release 与公开核对 | [GitHub Release v0.3.1](https://github.com/anncfei/api-lite/releases/tag/v0.3.1) 非草稿/非预发布，5 个资产均 `uploaded`；从公开 Release 重新下载安装包、CLI、`latest.json` 与 `SHA256SUMS`，四者 SHA-256 与本地最终产物一致；公开 `latest.json` 为 `version=0.3.1`（`pub_date=2026-12-31T17:38:01Z`），GitHub 资产 digest 与最终构建一致。前述 16 条旧桌面 E2E + 6 组 Runner E2E 均在**最终**安装包上执行 |

## 正式版本：v0.3.0 共享 Runner、桌面按需加载 UI 与独立 CLI

日期：2026-12-31（Asia/Shanghai）

状态：**已发布**。v0.3.0 annotated tag 指向 `6da3ef315555d29118d2f02940a1ff3fc3fdd70d`（PR #24 合并提交）；PR CI run `52896556660` / job `163761006922` 全绿（8m24s）。tag 后的最终构建、静默安装、旧桌面与 Runner E2E、GitHub Release 上传及公开资产核对均已完成；Release 非草稿、非预发布。

| 项目 | 结果 |
| --- | --- |
| 交付范围 | 共享 Rust Runner 内核、JSON/JUnit 报告与退出码 0/1/2/3/4、`apilite-cli run`、Tauri 单运行服务/进度/取消、按需加载 Runner UI、GUI 报告写入与回滚、进程内最近 50 条安全运行摘要；文件上传/multipart/二进制/GraphQL body、OAuth2、完整 `pm.*`、`persistScriptWrites` 持久化与跨进程历史仍不支持 |
| 构建修复与脚本 | `src-tauri/Cargo.toml` 增加 `default-run = "apilite"`，解决多二进制发行构建 `failed to find main binary`；`scripts/release.ps1` 在存在 `apilite-cli.exe` 时复制独立资产、计算校验值并追加 `SHA256SUMS` |
| 自动化门禁 | `npm run verify` exit 0：TypeScript 通过；Web **136/136**（19 文件）；Rust 127 单测 + 15 内核契约 + 6 CLI + 6 请求构造 + 14 报告/进度 + 7 Runner 服务契约 = **175**，合计 **311** 个 Web/Rust 检查；Vite 构建成功；fmt --check 与 clippy `--all-targets -- -D warnings` 通过；`git diff --check` 通过 |
| 实机验收 | 最终安装包静默安装 exit 0，`ProductVersion`/`FileVersion` 为 0.3.0；已安装应用上 `npm run test:e2e`（`E2E_OK`，16 条旧桌面链路）与 `npm run test:e2e:runner`（`RUNNER_E2E_OK`，6 组）通过：Runner 真实通过/断言失败/取消、JSON/JUnit 报告与 sentinel 无泄漏、报告写失败不替换旧目标、重复/等价目标前置拒绝、最近运行刷新 |
| 最终发布产物 | `ApiLite_0.3.0_x64-setup.exe`：**9,795,114 B（9.34 MiB）**，SHA-256 `A606C1CD359AC2429AF2ABA5258AB4FD117952D2F7F171F41681CB83819A88F7`；`.sig` 436 B，SHA-256 `65BEC827BE93166B6E7A581468A05C07B2F3E8BAB7149B8C1BC6A66DAE2C2C16`；`apilite-cli.exe`：**8,945,152 B**，SHA-256 `BBC499A982EF55A13D5538A29C51A8149E6932997D011B10AA3E336EE86476B8` |
| Release 与公开核对 | [GitHub Release v0.3.0](https://github.com/anncfei/api-lite/releases/tag/v0.3.0) 非草稿/非预发布，5 个资产均 `uploaded`；从公开下载地址重新下载安装包与 CLI，SHA-256 与 `SHA256SUMS` 一致；公开 `latest.json` 为 `version=0.3.0`，与本地产物及公开 `SHA256SUMS` 字节一致；GitHub 资产 digest 与本地最终构建一致。前述 16 条旧桌面 E2E + 6 组 Runner E2E 均在**最终**安装包上执行 |

## 未发布切片：v0.3.0 Runner 报告写入、reportCommitted 与最近运行摘要（切片 I）

日期：2026-12-31（Asia/Shanghai）

状态：**未发布，仅桌面后端/前端源码、单元/契约/组件测试与本地门禁**。版本号仍为 0.2.10；未改数据库 schema、依赖清单、更新/签名配置或发布物；未构建或发布安装包，未做真实 WebView/安装包调用报告或历史命令的动态验收，未实现 `persistScriptWrites` 持久化或跨进程历史。

| 项目 | 结果 |
| --- | --- |
| 源码（后端） | `src-tauri/src/runner.rs` 的 `RunResult.report_committed` 标识提交边界；`report.rs` 的 `commit_run_report` 仅在成功或无目标提交时设 true、失败设 false 并记录失败摘要。`runner_service.rs` 增加 `RunnerReportOptions`、`start_with_reports(plan, workspace, reports)` 与 `history()`：创建 worker 前同步拒绝空白路径、无文件名或等价重复目标（Windows 词法规范化）；worker 执行内核后提交可选 JSON/JUnit 目标，成功/失败/取消结果均在终态可见前记录一条有界安全摘要（最新在前、最多 50 条）。报告写失败不替换旧目标，返回可读的 `status=error`/退出码 4/`report_write_failed`；无目标提交不写盘但记录摘要。`commands.rs::runner_start` 增加可选 `reports`，新增并注册 `runner_history`；`cli.rs` 的报告路径复用 `commit_run_report`（不记录最近历史） |
| 源码（前端） | `src/types.ts` 增加 `RunnerReportOptions`、`RunnerRecentSummary` 与 `RunnerResult.reportCommitted`；`src/lib/ipc.ts` 的 `runnerStart(plan, workspace, reports)` 传可选报告目标，新增 `runnerHistory()`。`src/components/RunnerDialog.tsx` 用 `pickSavePath` 选择/清除 JSON 与 JUnit 路径（默认文件名 `apilite-run.json` / `apilite-run.xml`，前端拦截相同路径），开始运行传 trim 后目标；终态展示“报告已提交”及实际路径，或“报告写入失败”与退出码；底部“最近运行”显示当前进程内存摘要（runId、状态、退出码、通过/总数、完成时间），读取失败显式提示 |
| 单测/契约测试 | `src-tauri/tests/runner_service_contract.rs` 增至 7 项：双目标成功提交只记一次历史、写失败保留旧报告并记错误摘要且 `reportCommitted=false`/退出码 4、空白/无文件名/大小写与 `/./` 等价重复目标在 worker 前拒绝。`src/components/__tests__/RunnerDialog.test.tsx` 增至 8 项：选择报告目标并传递、展示已提交路径与最近历史；报告写失败错误终态且可重跑；相同目标禁用开始。既有测试全部保持通过 |
| 自动化测试 | `npm run verify` exit 0：TypeScript `tsc --noEmit` 通过；Web **136/136**（19 个测试文件）；Rust 127 个库单测 + 15 个内核契约 + 6 个 CLI 契约 + 6 个请求构造契约 + 14 个报告/进度契约 + 7 个 Runner 服务契约 = **175**；Vite 生产构建成功。Web 136 + Rust 175 + E2E 16 共 **327** 项通过（本轮新增 6 项） |
| 静态门禁 | 先经 `cargo fmt` 规范新增 Rust 代码，再以 `scripts/with-msvc.ps1` 运行 `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` 通过；`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` exit 0；`git diff --check` 通过 |
| E2E 回归 | 启动已安装的 v0.2.10（`D:\softs\ApiLite\apilite.exe`，设置 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`）后运行 `npm run test:e2e`，输出 `E2E_OK`（16/16 既有链路），随后停止进程。该结果只证明旧桌面功能未回归，**不证明 GUI 报告落盘、最近运行或新命令已随安装包交付/可动态调用** |
| 未交付/注意事项 | 最近运行只在当前进程内存，重启清空；报告目标由用户在原生保存对话框选择并可直接覆盖该普通文件（开始前只拒绝等价重复），不写入工作区快照或数据库；前端仍固定 `persistScriptWrites=false`；文件上传/表单多部分/二进制/GraphQL body 与 OAuth2 仍由内核拒绝；真实 WebView/安装包动态验收、安装/升级/报告写失败实测仍待发布准备切片；未改版本号、依赖、schema、打包/签名/更新配置，未打 tag、未构建或发布安装包 |

2026-12-31 官方源核验：npm `postman-cli` 仍为 `1.104.0`（2026-12-22T12:35:19Z）、`@usebruno/cli` `4.4.0`、`@hoppscotch/cli` `0.31.4`；Apifox 官方 changelog 实取最新 `2.8.61-alpha.1`（2026-12-22），另有 2.8.59 对并发合并/进度轮询/系统代理的修复；无 12-30 后新版本，不影响已批准切片 I。

## 未发布切片：v0.3.0 前端 IPC 与按需加载 Runner UI（切片 H）

日期：2026-12-30（Asia/Shanghai）

状态：**未发布，仅前端源码、单元/组件测试与本地门禁**。版本号仍为 0.2.10；未改后端、数据库 schema、依赖清单、更新/签名配置或发布物；未构建或发布安装包，未做真实 WebView 调用 Runner 命令的动态验收，未接入报告写出、`reportCommitted`、`persistScriptWrites` 持久化或跨进程历史。

| 项目 | 结果 |
| --- | --- |
| 源码 | `src/types.ts` 增加 Runner `WorkspaceSnapshot`、`RunPlan`、进度快照/事件、结果/失败类型；`src/lib/ipc.ts` 接入 `runnerStart(plan, workspace)`、`runnerPoll(runId)`、`runnerCancel(runId)`；新增 `src/lib/runnerWorkspace.ts` 投影集合/环境/全局变量、已启用请求头与保存的请求，剥离编辑器元数据；新增 `src/components/RunnerDialog.tsx`，由 `App.tsx` 使用 `React.lazy`/`Suspense` 按需加载；`src/store.ts` 增加 `runnerOpen/setRunnerOpen`，`CommandPalette` 增加运行入口。对话框支持集合/环境/请求选择、迭代、失败策略、最大尝试、重试间隔、运行超时、捕获策略；固定并发 1、预览 2048 字节、不持久化脚本写入。开始/取消/轮询按 `runId` 对账，运行中锁定配置与关闭，展示进度丢弃计数、取消中、失败、终态汇总/警告、失败断言和脱敏预览；结果只保存在当前弹窗内存 |
| 单测/组件测试 | 新增 `src/lib/__tests__/runnerWorkspace.test.ts` 2 项：投影集合/请求/环境/全局变量与已启用项、剥离编辑器元数据、保留认证/body/脚本字段、过滤非本集合请求；缺失可选值与空集合/空环境归一化。新增 `src/components/__tests__/RunnerDialog.test.tsx` 5 项：默认选择/开始参数/进度与终态展示/运行中禁关；取消与迭代/重试/超时/捕获参数/取消中锁定/终态 cancelled；`runner_panic` 失败展示且无结果；启动失败可重试；无请求集合禁用开始。`CommandPalette.test.tsx` 增加“打开 Runner（批量运行）”用例并设置 `runnerOpen` 断言，测试用例现共 6 项 |
| 自动化测试 | `npm run verify` exit 0：TypeScript `tsc --noEmit` 通过；Web **133/133**（19 个测试文件，较基线 +8）；Rust 127 个库单测 + 15 个内核契约 + 6 个 CLI 契约 + 6 个请求构造契约 + 14 个报告/进度契约 + 4 个 Runner 服务契约 = **172**；Vite 生产构建成功。Web 133 + Rust 172 + E2E 16 共 **321** 项通过 |
| 按需加载 | 真实 Vite 产物包含独立 `dist/assets/RunnerDialog-k_YadCUR.js`（19.92 kB，gzip 6.12 kB）；主入口 `index-BPoBT7AB.js` gzip 373.86 kB，相比切片 G 基线仅增约 1.2 kB，证明 Runner 弹窗未并入主入口 chunk。此构建产物只作分包证据，不是安装包 |
| 静态门禁 | `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` 通过；`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` 经 `scripts/with-msvc.ps1` 完整命令字符串运行通过；`git diff --check` 通过（提交前检查） |
| E2E 回归 | 启动已安装的 v0.2.10（`D:\softs\ApiLite\apilite.exe`）并开放 CDP 9222 后运行 `npm run test:e2e`，输出 `E2E_OK`（16/16 既有链路），随后停止进程。该结果只证明旧桌面功能未回归，**不证明 Runner UI 或新命令已随安装包交付/可动态调用** |
| 未交付/注意事项 | 未做真实 WebView 集成验收；取消回执、轮询过期响应、错误重试、终态/panic 渲染由 mock IPC 组件测试覆盖，不代替真实 Tauri 调用；轮询失败会保留上次进度并每 1 秒重试，直到取得终态或关闭；前端不持久化结果、不支持报告文件或历史；文件上传/表单多部分/二进制/GraphQL body 与 OAuth2 仍由内核拒绝；未改版本号、依赖、schema、打包/签名/更新配置，未打 tag、未构建或发布安装包 |

2026-12-30 官方源核验：npm `postman-cli` 仍为 `1.104.0`（2026-12-22T12:35:19Z）、`@usebruno/cli` `4.4.0`、`@hoppscotch/cli` `0.31.4`；Apifox 官方 changelog 实取最新 `2.8.61-alpha.1`（2026-12-22），另有 2.8.59 对并发合并/进度轮询/系统代理等修复，无 12-29 后新版本，不影响已批准切片 H。

## 未发布切片：v0.3.0 Runner Tauri 适配器（切片 G 后端）

日期：2026-12-29（Asia/Shanghai）

状态：**未发布，仅 Tauri 后端服务/命令与测试**。版本号仍为 0.2.10；未改数据库 schema、依赖清单、更新/签名配置或发布物；前端尚未调用新命令，没有 Runner UI、IPC 类型、按需加载改动或打包产物；未实现 `reportCommitted`、`persistScriptWrites` 或跨进程历史。

| 项目 | 结果 |
| --- | --- |
| 源码 | 新增 `src-tauri/src/runner_service.rs`（`lib.rs` 导出 `pub mod runner_service`）：`RunnerService::start(plan, workspace)` 在创建线程/传输前同步校验计划；同一时间最多一个运行，忙时返回 `runner_busy`；终态后替换运行并递增十六进制 `runId`；`poll(runId)` 返回当前运行的 `runId`、`running`/`cancelling`/`completed` 阶段、`RunProgressSnapshot` 与至多一个内核 `RunResult`/`RunnerFailure`，旧或未知 ID 返回 `runner_not_found`；`cancel(runId)` 只设置协作取消令牌并幂等返回 `accepted`。worker 通过工厂取得与 CLI 相同的受限 `ReqwestTransport`（`cli::new_runner_transport` 仅公开 crate 内工厂），复用 `execute_plan_with_progress`、`SystemClock` 和 `RunProgress`，以 `catch_unwind` 将意外 panic 收敛为 `runner_panic`/退出码 4 且不复制 panic 文本；服务/运行 drop 取消并 join worker。`AppState` 新增 `Arc<RunnerService>`；`commands.rs` 注册经 `#[tauri::command(async)]` 标记的 `runner_start`/`runner_poll`/`runner_cancel`，窗口关闭与进程退出调用 `cancel_all`；`runner.rs` 只增加 `validate_run_plan` 封装 |
| 服务契约 | 新增 `src-tauri/tests/runner_service_contract.rs` 4 项全部通过：`completed_run_exposes_kernel_result_progress_and_idempotent_cancel`、`busy_cancel_and_replacement_never_relabel_a_run`、`invalid_plan_is_rejected_before_spawning_or_consuming_an_id`、`worker_panic_is_contained_as_a_stable_failure_not_a_live_run`。覆盖真实内核后台完成、进度终态、忙态、取消、替换后旧 ID 失效、无效计划不创建 worker 且不消耗编号、panic 收敛与负载不泄露 |
| 自动化测试 | `npm run verify` exit 0：TypeScript `tsc --noEmit` 通过；Web 125/125（17 个文件）；Rust 127 个库单测 + 15 个既有内核契约 + 6 个 CLI 契约 + 6 个请求构造契约 + 14 个报告/进度契约 + 4 个 Runner 服务契约 = **172**；Vite 生产构建成功。Web 125 + Rust 172 + E2E 16 共 **313** 项通过（本轮新增服务契约 4 项） |
| 静态门禁 | `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` 通过；严格 clippy `-D warnings` 经 `scripts/with-msvc.ps1` 使用完整命令字符串运行通过；`git diff --check` 通过（提交前检查） |
| E2E 回归 | 启动已安装的 v0.2.10（`D:\softs\ApiLite\apilite.exe`）并开放 CDP 9222 后运行 `npm run test:e2e`，输出 `E2E_OK`（16/16 既有链路），随后停止进程。该结果只证明旧桌面功能未回归，**不证明新命令已被前端调用或随安装包发布** |
| 未交付/注意事项 | 本轮只完成后端适配器，未做前端 IPC/UI/按需加载；命令只返回内核结果与进度，不写报告文件、不填充 `reportCommitted`、不持久化脚本变量或最近摘要；取消是协作式的，终态由内核决定；`runner_start`/`runner_poll` 的相位与旧 `runId` 规则由服务测试验证，未做真实 WebView 调用新命令的动态验收；未改版本号、依赖、schema、打包/签名/更新配置，未打 tag、未构建或发布安装包 |

2026-12-29 官方源核验：npm `postman-cli` 最新 `1.104.0`（发布 2026-12-22T12:35:19Z）、`@usebruno/cli` `4.4.0`（2026-11-24）、`@hoppscotch/cli` `0.31.4`（2026-08-28）；GitHub 最新 Release Bruno `v4.4.0`、Hoppscotch `2026.11.1`；Apifox 官方 changelog 重新实取最新显示 **`2.8.61-alpha.1`（2026-12-22）**（还有 2.8.59/2.8.58/2.8.57/2.8.56，修正此前只记录 2.8.55-alpha.1 的旧快照）。12-28 至 12-29 窗口未见新的官方发布；该更正不改变已批切片顺序，也不引用未核验的套餐/额度或宣称功能对齐。

## 未发布切片：v0.3.0 内核切片 F（有界进度、报告提交与最近运行摘要）

日期：2026-12-28（Asia/Shanghai）

状态：**未发布，仅库内内核/报告 API 与测试**。版本号仍为 0.2.10；未改数据库 schema、依赖清单、更新/签名配置或发布物；未接入 Tauri 命令、CLI 或 GUI Runner，未实现 `reportCommitted` 适配器字段、`persistScriptWrites` 持久化或前端改动。

| 项目 | 结果 |
| --- | --- |
| 源码 | 新增 `src-tauri/src/runner_progress.rs`（`lib.rs` 导出 `pub mod runner_progress`）：`RunProgress` 默认保留 256 条、容量夹取到 1–1024，`RunProgressEventKind` 为 `runStarted`/`caseStarted`/`retryScheduled`/`caseFinished`/`runFinished`，事件不含请求/响应、预览、脚本、警告或原始错误；`snapshot`/`drain`/`latest` 提供单调序列号与丢弃计数，新运行重置环。`runner.rs` 新增 `execute_plan_with_progress` 并由内核在开始、重试、终态与结束处发出安全事件；原 `execute_plan` 签名和行为保持。`report.rs` 新增 `RecentRunSummary`、`RecentRunHistory`（进程内、最新在前、硬上限 50、只含运行元数据/计数，不持久化）；`write_report_files` 先校验并暂存全部目标，再备份切换，中途失败时删除新文件、恢复原文件并清理临时文件；`commit_run_report` 仅在写出成功后返回 `Ok(RunReport)`，失败时标记 `status=error`/退出码 4/`report_write_failed`、保留原 cases/summary、记录失败摘要并返回错误 |
| 单测 | `runner_progress.rs` 3 项：`capacity_is_clamped_and_ring_drops_oldest_events`、`drain_preserves_gap_counter_and_begin_resets_for_next_run`、`serialized_events_use_a_tagged_camel_case_shape`；Rust 库单测合计 127 |
| 集成测试 | `src-tauri/tests/runner_report_contract.rs` 共 14 项全部通过；在原有 4 项报告测试外新增 10 项：`progress_events_follow_real_retry_bail_and_skip_lifecycle`（真实 FLOW-04 生命周期、4 个计划用例、重试 1→2、失败/跳过/终态摘要与安全字段）、`a_slow_consumer_only_loses_oldest_events_and_never_blocks_execution`、`pre_cancelled_run_emits_skipped_cases_without_calling_transport`、`a_rejected_configuration_does_not_emit_or_reset_progress`、`commit_success_writes_targets_replaces_old_files_and_records_safe_history`、`commit_write_failure_dominates_the_run_and_records_an_error_summary`、`commit_without_targets_is_volatile_history_only_and_retains_run_status`、`recent_history_is_hard_bounded_at_fifty_and_keeps_newest_first`、`multi_target_switch_rolls_back_an_existing_file_when_a_later_target_fails`、`duplicate_report_destination_is_rejected_before_writing` |
| 夹具覆盖 | 仍为既有 18 个场景（10 个行为、4 个配置拒绝、4 个报告）；本轮在既有报告契约测试内增加进度/提交断言，不新增或重命名 golden fixture。future checks 中依赖 Tauri/GUI 消费者或 `reportCommitted` 的检查不计为通过 |
| 自动化测试 | `npm run verify` exit 0：TypeScript `tsc --noEmit` 通过；Web 125/125（17 个文件）；Rust 127 个库单测 + 15 个既有内核契约 + 6 个 CLI 契约 + 6 个请求构造契约 + 14 个报告/进度契约 = 168（另 main 0、doc 0）；Vite 生产构建成功。Web 125 + Rust 168 + E2E 16 共 **309** 项通过（基线 Rust 155、总计 296，本轮新增 3 单测 + 10 集成 = 13） |
| 静态门禁 | `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` 通过；严格 clippy `-D warnings` 在 `scripts/with-msvc.ps1` 环境运行通过（需向其传一条完整命令字符串，避免外层 PowerShell 吞掉 `--`）；`git diff --check` 通过 |
| E2E 回归 | 启动已安装的 v0.2.10（`D:\softs\ApiLite\apilite.exe`）并开放 CDP 9222 后运行 `npm run test:e2e`，输出 `E2E_OK`（16/16 既有链路），随后停止进程。该结果只证明旧桌面功能未回归，**不证明本轮内核 API 已接入应用或随安装包发布** |
| 未交付/注意事项 | 仅库内 API：无 Tauri 命令、GUI Runner、CLI 进度/提交接入；无跨进程最近历史、`reportCommitted` 适配器字段或 `persistScriptWrites` 持久化；没有发布包、tag、版本号或 schema 变更。进度环丢弃最旧事件属于明确的降级语义，不承诺逐事件无损；`drain` 不重置丢弃计数；提交失败时不得呈现成功退出或把旧报告当成本次产物；多目标切换是尽力回滚（同一卷 rename/备份），不承诺崩溃一致性文件系统事务 |

本切片是 v0.3.0 的第六个内核实现增量，不是完整 ADR-0005 验收，不创建 tag、不构建或上传安装包。编排与发布观察：2026-12-28 官方市场仍为 Postman CLI 1.104.0、Bruno 4.4.0、Hoppscotch 0.31.4、Apifox 2.8.55-alpha.1，无新变化，不改变已批切片顺序。

## 未发布切片：v0.3.0 内核切片 E（CLI `run` 最小闭环）

日期：2026-12-25（Asia/Shanghai）

状态：**未发布，仅源码构建的 `apilite-cli` 与库内 CLI 适配器**。版本号仍为 0.2.10；未改数据库 schema、依赖清单、更新/签名配置或发布物；未接入 GUI Runner 或 Tauri 命令，未实现 `persistScriptWrites` 持久化与 `reportCommitted` 适配器字段。`apilite-cli` 不随 0.2.10 安装包发布。

| 项目 | 结果 |
| --- | --- |
| 源码 | 新增 `src-tauri/src/cli.rs`、`src-tauri/src/bin/apilite-cli.rs` 与 `src-tauri/tests/cli_contract.rs`（`lib.rs` 导出 `pub mod cli`）。`apilite-cli run --workspace <path\|-> --collection <id>` 读取 `WorkspaceSnapshot` JSON（文件或 stdin）并调用同一 `execute_plan`；参数解析、报告写入、stdout/stderr 限量和真实 reqwest `RunnerTransport` 适配器均在 CLI 模块内，无第二套执行/脱敏规则。 |
| 模块单测 | `cli.rs` 新增 6 项：`utf8_truncation_never_splits_a_character_and_respects_the_byte_limit`、`single_line_replaces_terminal_controls_and_line_separators`、`case_line_is_bounded_single_line_and_scrubs_its_id_and_reason`、`progress_budget_truncates_once_and_keeps_the_notice_within_budget`、`summary_lines_scrub_untrusted_reason_text`、`cancelled_run_returns_exit_three_and_a_cancelled_summary`；Rust 库单测合计 124 |
| CLI 契约测试 | `src-tauri/tests/cli_contract.rs` 共 6 项全部通过，启动真实 `CARGO_BIN_EXE_apilite-cli` 并使用本机回环 HTTP 服务：`passing_run_prints_redacted_summary_and_writes_json_and_junit`、`failing_assertion_returns_exit_one_and_failed_reports`、`invalid_configuration_returns_exit_two_before_writing_reports`、`report_write_failure_returns_exit_four_and_redacts_stderr_paths`、`help_runs_without_workspace_and_exits_zero`、`summary_only_prints_exactly_the_two_summary_lines`。覆盖 pass/fail/config/report-write-failure 退出码、stdout 机密值缺席、真实 JSON/JUnit 报告落盘与失败路径脱敏 |
| 夹具覆盖 | 仍为 18 个场景：10 个行为场景、4 个配置拒绝、4 个报告场景；由既有 `runner_contract.rs`（15）、`runner_request_contract.rs`（6）、`runner_report_contract.rs`（4）驱动，CLI 契约以最小快照覆盖适配器闭环。CLI 不新增 golden fixture，依赖 CLI 消费者、`reportCommitted` 或 stdout/stderr 的 future checks 不计为通过 |
| 自动化测试 | `npm run verify` exit 0：TypeScript `tsc --noEmit` 通过；Web 125/125（17 个文件）；Rust 124 个库单测 + 15 个既有内核契约 + 6 个 CLI 契约 + 6 个请求构造契约 + 4 个报告契约 = 155（另 main 0、doc 0）；Vite 生产构建成功。Web 125 + Rust 155 + E2E 16 共 **296** 项通过 |
| 静态门禁 | `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` 通过；`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` 通过（在 `scripts/with-msvc.ps1` 构建环境下运行，无警告）；`git diff --check` 通过 |
| E2E 回归 | 启动已安装的 v0.2.10（`D:\softs\ApiLite\apilite.exe`，ProductVersion 0.2.10）并开放 CDP 9222 后运行 `npm run test:e2e`，输出 `E2E_OK`（16/16 既有链路）；测试后已停止进程。该结果只证明既有桌面功能未回归，**不证明 CLI 已接入应用或随安装包发布** |
| 已实现范围 | `run` 支持 `--environment <id>`、可重复 `--request <id>`、`--iterations 1..=10000`、`--failure-policy continue\|bail`、`--max-attempts 1..=5`、`--delay-ms 0..=60000`、`--run-timeout-ms 1..=1800000`、`--capture none\|failures\|all`、`--preview-bytes 0..=4096`、可重复 `--var KEY=VALUE`、显式 `--inherit-process-env`、`--summary-only`、`--json <path>`、`--junit <path>`、`--help/-h`。退出码 0 通过、1 断言/请求失败、2 用法/加载/配置、3 取消、4 内部/报告/输出失败；`--json`/`--junit` 不能同路径；报告写失败先输出脱敏 stderr，再以 `mark_report_write_failed` 使结果 `status=error`/退出码 4。stdout 默认每物化用例一行（`case <id> status=... durationMs=... reason=...`）加两行汇总，每行 ≤512 字节（含换行）、进度部分总量 ≤4 MiB（超限停止追加并输出截断提示）；stderr 单行 ≤1024 字节；workspace 输入 ≤64 MiB。默认不继承进程环境变量、不读取系统代理/Cookie/凭据、不跟随重定向、无持久 cookie jar、不持久化脚本写入、不加载网络脚本；`--inherit-process-env` 是显式 opt-in，`--var` 覆盖继承值。进程 Ctrl+C/Ctrl-Break 取消通过 `CancellationToken` 传播到在途请求和响应体读取；错误输出均脱敏后截断，响应体沿用 300 MiB 硬上限 |
| 未交付/注意事项 | 仅 Windows x64 源码二进制（`cargo build --manifest-path src-tauri/Cargo.toml --bin apilite-cli`），未打包进安装包，无可下载 Release 资产；只接受 `WorkspaceSnapshot` JSON，不是 Postman/OpenAPI 导入器。无 Tauri 命令、GUI Runner、最近运行摘要、`reportCommitted`、`persistScriptWrites` 持久化；multipart/文件上传/二进制/GraphQL body、OAuth2、系统代理/凭据自动发现不支持且按内核约定处理。真实 OS 信号注册、stdin 输入和 `--inherit-process-env` 未有专门集成测试；取消由 `run_with_io` 注入 token 覆盖，CLI 进程级信号监听仅编译/启动验证，不将未测组合写成已验收。既有 `runner_contract.rs` 匹配器仍跳过 `junit`、`reportCommitted`、`persistenceMutations` |

本切片是 v0.3.0 的第五个内核实现增量，不是完整 ADR-0005 验收，不创建 tag、不构建或上传安装包。市场核验到 2026-12-25：`postman-cli` 1.104.0、`@usebruno/cli` 4.4.0、`@hoppscotch/cli` 0.31.4 与 Apifox changelog 2.8.55-alpha.1（2026-11-09）均无新变化。

## 未发布切片：v0.3.0 内核切片 D（报告契约、统一 taint 与报告写失败退出码）

日期：2026-12-24（Asia/Shanghai）

状态：**未发布，仅库内内核/报告 API 与测试**。版本号仍为 0.2.10；未改数据库 schema、依赖清单、更新/签名配置或发布物；未接入 Tauri 命令、CLI 或 GUI Runner，未实现 `persistScriptWrites` 持久化与 `reportCommitted` 适配器字段。

| 项目 | 结果 |
| --- | --- |
| 源码 | 新增 `src-tauri/src/report.rs`（`lib.rs` 导出 `pub mod report`）：`RunReport::from_result`、`to_json_bytes`、`to_junit_bytes`、`write_report_files`；`src-tauri/src/runner.rs`：tainted 自由文本统一替换为 `[REDACTED: secret read]`、warnings 变体擦除、诊断文本先脱敏后按 UTF-8 边界截到 1024 字节、`ErrorInfo.message` 恒存在、`RunResult::mark_report_write_failed`；`src-tauri/tests/runner_report_contract.rs`：新增 4 项真实内核集成测试 |
| 单测与集成测试 | `report.rs` 新增 4 项单测（UTC 毫秒时间戳、三位小数耗时、XML 转义与非法控制字符剔除、UTF-8 截断边界）；`src-tauri/tests/runner_report_contract.rs` 4 项全部通过：`report_fixtures_match_contract_and_write_clean_reports`、`report_write_failure_marks_internal_error_and_leaves_no_partial_file`、`oversized_json_is_rejected_but_junit_still_renders_without_previews`、`junit_maps_skipped_and_cancelled_and_escapes_text`；既有 `runner_contract.rs` 15 项、`runner_request_contract.rs` 6 项与其余 lib 单测同时通过 |
| 夹具覆盖 | 18 个场景全部启用：10 个行为场景（`VAR-01`、`ASSERT-01/02`、`ERR-01/02/03`、`FLOW-01`–`FLOW-04`）、4 个配置拒绝（`CONFIG-01`–`CONFIG-04`）与 4 个报告场景（`REPORT-01`–`REPORT-04`）。`REPORT-01`–`03` 由真实内核驱动后经报告 API 落盘到临时目录，逐字段部分匹配 expected 并扫描 JSON/JUnit 禁止子串；`REPORT-04` 用缺父目录的真实 I/O 失败替代夹具 `failWith` 注入，验证 `status=error`、退出码 4、`termination.reason=report_write_failed`、原 cases/summary 保留且无部分文件。依赖 CLI/GUI 消费者、`reportCommitted` 或 stdout/stderr 的 future checks 不计为通过 |
| 自动化测试 | `npm run verify` exit 0：TypeScript `tsc --noEmit` 通过；Web 125/125（17 个文件）；Rust 118 个库单测 + 15 个既有内核契约 + 6 个请求构造契约 + 4 个报告契约 = 143（另 main 0、doc 0）；Vite 生产构建成功。加 E2E 16 项共 284 项通过 |
| 静态门禁 | `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` 通过；`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` 通过（无警告）；`git diff --check` 通过 |
| E2E 回归 | 启动已安装的 v0.2.10（`D:\softs\ApiLite\apilite.exe`，ProductVersion 0.2.10）并开放 CDP 9222 后运行 `npm run test:e2e`，输出 `E2E_OK`（16/16 既有链路）；测试后已停止进程。该结果只证明既有桌面功能未回归，**不证明切片 D 报告 API 已接入应用** |
| 已实现范围 | JSON 报告固定字段顺序：`schemaVersion`（`apilite.runner.report/v1`）、`runId`（UUID）、UTC 毫秒 RFC3339 `startedAt`/`finishedAt`、`durationMs`、`status`、`exitCode`、`plan`（不含 `runtimeVariables`）、`termination`、`summary`、`cases`、`warnings`。JUnit：testsuites/testsuite 计数与顶层耗时、`apilite.<collectionId>` 类名与 `<requestId>#<iteration>.<occurrence>`、三位小数耗时、`apilite.status`/`apilite.exitCode` properties、failure/error/skipped 映射、XML 1.0 转义并剔除非法控制字符、不含响应预览。渲染或序列化超过 16 MiB 返回 `report_write_failed` 而不截断；`write_report_files` 先渲染校验所有目标，再以同目录临时文件 + rename 原子替换，失败清理临时文件。tainted 用例的断言名、断言错误与 `error.message` 统一为 `[REDACTED: secret read]`，`responsePreview` 省略并标 `secret_taint`，hash/bytes 保留；warnings 与未 taint 文本按已知 secret 变体擦除后截到 1024 字节 |
| 未交付/注意事项 | 仅库内 API：无 Tauri 命令、CLI、GUI Runner 或最近运行摘要、`reportCommitted`、`persistScriptWrites` 持久化；报告写出需由后续 CLI/UI 调用 `write_report_files` 并在失败时调用 `mark_report_write_failed` 才成为用户可见结果。JUnit 的 `failure` 文本由失败断言 ID 与脱敏/截断后的错误文本拼接；`warnings` 为运行级列表，无逐用例 taint 标记，故只做变体擦除。既有 `runner_contract.rs` 匹配器仍跳过 `junit`、`reportCommitted`、`persistenceMutations`，报告断言只由 `runner_report_contract.rs` 覆盖 |

本切片是 v0.3.0 的第四个内核实现增量，不是完整 ADR-0005 验收，不创建 tag、不构建或上传安装包。

## 未发布切片：v0.3.0 内核切片 C（请求构造广度与敏感值边界）

日期：2026-12-23（Asia/Shanghai）

状态：**未发布，仅库内内核与测试**。版本号仍为 0.2.10；未改数据库 schema、依赖清单、更新/签名配置或发布物；未接入 Tauri 命令、CLI、GUI Runner 或报告写出。

| 项目 | 结果 |
| --- | --- |
| 源码 | `src-tauri/src/runner.rs`：扩展 `RunnerRequest` 的 body、auth、cookies 与动态变量请求构造；请求发送前解析模板与动态值，构造派生凭据脱敏集；实际交给 `RunnerTransport` 的请求与脱敏的 `observedRequests`/预览分离。`src-tauri/tests/runner_request_contract.rs`：新增真实内核集成测试 |
| 集成测试 | `src-tauri/tests/runner_request_contract.rs` 共 6 项全部通过：`body_modes_match_frontend_encoding_and_defaults`、`auth_modes_set_headers_and_query_with_encode_uri_component_rules`、`cookies_merge_single_header_and_reject_invalid_pairs`、`dynamic_variables_are_generated_and_scoped_values_win`、`observed_requests_and_previews_are_redacted_without_mutating_transport_input`、`unsupported_request_constructs_fail_before_transport`；既有 `runner_contract.rs` 15 项与 lib 单测 114 项同时通过 |
| 夹具覆盖 | 仍为 10 个行为场景（`VAR-01`、`ASSERT-01/02`、`ERR-01/02/03`、`FLOW-01`–`FLOW-04`）与 4 个配置拒绝（`CONFIG-01`–`CONFIG-04`）；本切片请求构造由专门契约测试启用，不把未启用夹具或 future checks 计为通过；4 个 `REPORT-*` 场景仍未启用 |
| 自动化测试 | `npm run verify` exit 0：TypeScript `tsc --noEmit` 通过；Web 125/125（17 个文件）；Rust 114 个库单测 + 15 个既有内核契约 + 6 个请求构造契约 = 135（另 main 0、doc 0）；Vite 生产构建成功。加 E2E 16 项共 276 项通过 |
| 静态门禁 | `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` 通过；`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` 通过（在 `scripts/with-msvc.ps1` 的构建环境下运行；无警告） |
| E2E 回归 | 启动已安装的 v0.2.10（ProductVersion/FileVersion 均为 0.2.10）并开放 CDP 9222 后运行 `npm run test:e2e`，输出 `E2E_OK`（16/16 既有链路）；测试后已停止进程。该结果只证明既有桌面功能未回归，**不证明切片 C 内核已接入应用** |
| 已实现范围 | body：`none` / `raw` / `json` / `xml` / `html` / `urlencoded`，包含显式 Content-Type 与缺省派生、enabled 字段、模板与动态变量解析；auth：`none` / `basic` / `bearer` / `apikey`（header/query，query 使用 form-urlencoded 编码）；cookies 按声明顺序合并为单请求头并校验非法键值；前端同名动态变量集合的形状生成且显式作用域值优先；派生凭据参与对 `observedRequests`/显式捕获预览的脱敏，传输层仍收到未脱敏的实际请求；未实现的文件/表单多部分/二进制/GraphQL body 与 OAuth2 等在执行前拒绝且零传输 |
| 未交付/注意事项 | 仅库内 API，无 Tauri 命令/CLI/GUI 入口；文件上传、表单多部分、二进制/GraphQL body、OAuth2 授权流与完整 `pm.*` 动态 API 不支持；无 taint 自由文本统一 `[REDACTED: secret read]`、warnings 之外的报告输出、最近运行摘要、JSON/JUnit 序列化/落盘、`reportCommitted`、`persistScriptWrites`。现有隐私脱敏的短值阈值/变体规则保持不变，极短派生值不作为自由文本无限替换；模板继续最多 10 层。夹具匹配器仍跳过 `junit`、`reportCommitted`、`persistenceMutations` |

本切片是 v0.3.0 的第三个内核实现增量，不是完整 ADR-0005 验收，不创建 tag、不构建或上传安装包。

## 未发布切片：v0.3.0 内核切片 B（流程控制、时间/取消守卫与迭代语义）

日期：2026-12-22（Asia/Shanghai）

状态：**未发布，仅库内内核与测试**。版本号仍为 0.2.10；未改数据库 schema、依赖清单、更新/签名配置或发布物；未接入 Tauri 命令、CLI、GUI Runner 或报告写出。

| 项目 | 结果 |
| --- | --- |
| 源码 | `src-tauri/src/runner.rs`：内核游标执行、`delayMs`/`runTimeoutMs` 真实等待与截止、取消/超时优先级、运行时用例上限、结构化 warnings；`src-tauri/src/scripts.rs`：QuickJS prelude 新增 `pm.execution.setNextRequest` 与旧别名 `postman.setNextRequest`；`src-tauri/src/models.rs`：`ScriptOutcome.runner_control`（`serde(skip)`，不改变现有交互式脚本结果）；`src-tauri/src/http.rs` 仅补测试 fixture 字段 |
| 集成测试 | `src-tauri/tests/runner_contract.rs` 共 15 项全部通过；相比切片 A 新增 8 项：延迟只在用例之间等待且预算可在间隙停止、运行时 10000 用例上限、重试间隙显式取消不发送下一次、真实时钟在途超时、真实时钟在途取消、失败重试丢弃其流程且后续尝试可覆盖预请求流程、未知流程目标记控制错误并保留默认游标、bail 优先于主动 stop 并跳过全部剩余迭代 |
| 夹具覆盖 | 18 个场景中启用 10 个行为场景（`VAR-01`、`ASSERT-01/02`、`ERR-01/02/03`、`FLOW-01`–`FLOW-04`）与 4 个配置拒绝（`CONFIG-01`–`CONFIG-04`）；4 个 `REPORT-*` 场景仍未启用。41 项 future checks 不整体计为通过 |
| 自动化测试 | `npm run verify` exit 0：TypeScript `tsc --noEmit` 通过；Web 125/125（17 个文件）；Rust 114 个库单测 + 15 个内核契约集成测试 = 129（另 main 0、doc 0）；Vite 生产构建成功。加 E2E 16 项共 270 项通过 |
| 静态门禁 | `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` 通过；`scripts/with-msvc.ps1` 环境下的 `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets` exit 0，日志无 warning/error（未追加 `-D warnings`） |
| E2E 回归 | 本机 WebView2 159.0.4402.72 忽略 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`；临时在 `src-tauri/tauri.conf.json` 的 main 窗口添加 `additionalBrowserArgs: "--remote-debugging-port=9222"`，以 `npm run dev` 启动包含本切片的 debug 构建，CDP 9222 可用后运行 `npm run test:e2e` 输出 `E2E_OK`（16/16 既有链路）。临时配置已还原、未提交，进程已停止。此结果针对 dev 构建，不是已安装的 v0.2.10 安装包，也不证明切片 B 已接入桌面 UI |
| 已实现范围 | `setNextRequest(string|null)`：requestId 精确优先、唯一显示名回退；未知/歧义目标报 `next_request_not_found`/`next_request_ambiguous` 控制错误并保留默认游标，`null` 以 `next_request_stop` 正常提前结束，重访递增 occurrence；失败尝试的流程被丢弃，最终通过/失败的尝试才生效；旧 `postman.setNextRequest` 别名每次运行一条 `legacy_postman_api` 警告。`delayMs` 经可注入 `RunnerClock::wait_ms` 在用例之间等待（首条前/末条后不等待），`runTimeoutMs` 覆盖等待与在途请求；`SystemClock` 的 `RunDeadlineGuard` 以可停止的截止守卫中断在途运行，超时为 `run_time_limit`、剩余 skipped，显式取消优先并返回 3。执行循环达到 10000 用例后以 `case_limit`/退出码 1 终止 |
| 未交付/注意事项 | 仍无完整 body/auth/cookie/动态变量请求构造；无 taint 自由文本统一 `[REDACTED: secret read]`；无 warnings 之外的完整报告输出、最近运行摘要、JSON/JUnit 序列化/落盘、`reportCommitted`、`persistScriptWrites` 或 GUI/CLI 入口。匹配器仍显式跳过 `junit`、`reportCommitted`、`persistenceMutations`，不把夹具期望当作已实现 |

本切片是 v0.3.0 的第二个内核实现增量，不是完整 ADR-0005 验收，不创建 tag、不构建或上传安装包。

## 未发布切片：v0.3.0 共享执行内核第一切片

日期：2026-12-21（Asia/Shanghai）

状态：**未发布，仅库内内核与测试**。版本号仍为 0.2.10；未改数据库 schema、依赖清单、更新/签名配置或发布物；未接入 Tauri 命令、CLI、GUI Runner 或报告写出。

| 项目 | 结果 |
| --- | --- |
| 源码 | 新增 `src-tauri/src/runner.rs`；`src-tauri/src/lib.rs` 导出 `runner` 模块；`src-tauri/src/privacy.rs` 导出 `scrub_secret_text` 供预览基础脱敏复用 |
| 内核契约集成测试 | 新增 `src-tauri/tests/runner_contract.rs` 7 项全部通过：5 项测试函数分别以真实内核启用 `VAR-01`、`ASSERT-01`、`ASSERT-02`、`ERR-01`、`ERR-02`（请求/响应走确定性 mock 传输），并启用 `CONFIG-01`–`CONFIG-04` 验证配置拒绝；另覆盖模板环/未知占位符、重试作用域隔离与仅最终断言计数、`bail` 后 skipped 物化、默认值与捕获预览开关 |
| 自动化测试 | `npm run verify` exit 0：TypeScript `tsc --noEmit` 通过；Web 125/125（17 个文件）；Rust 114 个库单测 + 7 个内核契约集成测试 = 121（另 main 0、doc 0）；Vite 生产构建成功。加 E2E 16 项共 262 项测试通过；18 个契约场景中仍只有上述 5 个行为场景与 4 个配置拒绝被内核测试启用，41 项 future checks 不整体计为通过 |
| 静态门禁 | `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` 通过；`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` 通过 |
| E2E 回归 | 启动已安装的 v0.2.10 并开放 CDP 9222 后运行 `npm run test:e2e`，输出 `E2E_OK`（16 条既有链路）；测试后停止进程。此结果只证明既有桌面功能未回归，不证明本切片内核已接入应用 |
| 实现边界 | `execute_plan` 是库 API：覆盖计划/快照校验、变量优先级/tombstone/最多 10 层模板、method/url/headers 构造与预脚本改写、真实 QuickJS 脚本断言与取消/错误、当次尝试隔离与最终提交、重试、bail、稳定 ID、内存 `RunResult`/摘要/退出码 0/1/2/3 和响应摘要/基础预览脱敏。`RunnerTransport`、`RunnerClock`、`CancellationToken` 可注入；内核契约测试无真实网络请求 |
| 未交付/注意事项 | 尚无 body/auth/cookie/动态变量完整请求构造；无 `setNextRequest`、`delayMs` 实际等待或 `runTimeoutMs` 执行期截止（当前仅入口校验，不应作为已生效超时）；`persistScriptWrites=true` 显式拒绝；无 tainted 自由文本统一替换、warnings、最近运行摘要、JSON/JUnit 序列化/报告文件、`reportCommitted`、CLI 安全输出或 GUI 集成。测试匹配器显式跳过 `junit`、`reportCommitted`、`persistenceMutations`，不把夹具期望当作已实现 |

本切片是 v0.3.0 的首个内核实现增量，不是完整 ADR-0005 验收，不创建 tag、不构建或上传安装包。

## 未发布切片：v0.3.0 执行契约 ADR 与 fixtures

日期：2026-12-20（Asia/Shanghai）

状态：**contract-only，未发版**。版本号仍为 0.2.10；不修改 Rust/生产运行代码、数据库 schema、发布配置，不构建或上传安装包。

| 项目 | 结果 |
| --- | --- |
| 契约文档 | 新增 `docs/decisions/runner.md`（ADR-0005）；夹具说明 `tests/fixtures/runner/README.md` |
| 契约数据 | 6 个 suite、18 个场景、12 个需求编号、41 项 future checks；均为 JSON 数据，未接入应用/CLI 执行链路 |
| 数据自检 | 新增 `src/lib/__tests__/runnerContract.test.ts` 4 项：需求双向映射、脚本文本可解析、拒绝零副作用/摘要与 JUnit 派生一致、脱敏期望不含合成 sentinel |
| 自动化测试 | Web 125/125（17 个测试文件）、Rust 114/114、E2E 16/16，共 255 项通过 |
| 构建门禁 | `npm run verify` 通过（typecheck + Web + Rust + 生产构建）；`cargo fmt --check` 通过；clippy（`RUSTFLAGS=-D warnings`）通过 |
| E2E | 已安装的 v0.2.10 上运行 `npm run test:e2e` 输出 `E2E_OK`（16 项既有回归）；未生成新的安装产物 |
| 安全边界 | 夹具内只有明显合成的 sentinel 与占位主机；不含真实凭据、私有路径或可自动联网的脚本 |

本切片只证明契约文本、夹具数据与现有 v0.2.10/测试门禁一致，**不证明** Runner、执行内核、报告生成器或 CLI 已实现，也不构成 v0.3.0 发布记录。

## v0.2.10

日期：2026-12-19

| 项目 | 结果 |
| --- | --- |
| 安装包 | `ApiLite_0.2.10_x64-setup.exe`（6,626,678 bytes，6.32 MiB） |
| SHA-256 | `30125C6979818E497ED04472EDD8460E250F93199CAC508C564D6AB5AB85CF97` |
| 签名 | `ApiLite_0.2.10_x64-setup.exe.sig`（minisign，440 bytes） |
| 自动化测试 | Rust 114/114、Web 121/121（16 个测试文件）、E2E 16/16（总 251） |
| 构建门禁 | `npm run verify` 通过（typecheck + Web + Rust + 生产构建）；`cargo fmt --check` 通过；`cargo clippy --all-targets -- -D warnings` 通过 |
| 安装验收 | 在 v0.2.9 上 NSIS 静默安装 exit 0；合并后在现有安装上再次静默安装最终产物 exit 0；已安装应用 ProductVersion/FileVersion=0.2.10，22,916,096 bytes；安装后既有数据库大小与修改时间保持不变，最终产物 E2E 16/16 |
| 数据库 | 无 schema/Rust 数据层变更（`user_version` 保持 4） |
| 回滚方案 | 卸载 0.2.10 后重装 0.2.9；数据库保持 v4，无需迁移 |

- 复现：在已安装的 v0.2.9 上运行新增的命令面板 E2E，Ctrl+K 选择“打开设置”后目标对话框 3 秒内不可见并失败；新构建的 v0.2.10 上同一路径通过。
- 产物：第一次构建用于合并前源码验证（6,625,280 bytes，SHA-256 `86FE935B00A0E6113048EABF14AC80947ECB0A2B269D7936489817A074937013`）；打 tag 后在 `945096f` 上重新运行 `npm run release` 得到最终上传产物 6,626,678 bytes / `30125C69…CF97`，并重新执行安装与全部 E2E；README 与本表记录最终产物哈希。
- 命令面板：`CommandPalette.run()` 先执行动作、在 `finally` 中关闭面板；E2E 依次通过 Ctrl+K 打开“设置”“环境变量”“导入”，断言目标对话框可见、初始焦点位于目标弹窗内、面板隐藏，Escape 只关闭目标弹窗；原有弹窗快捷键守卫、z-index 与焦点恢复回归通过。
- 弹窗层级与焦点：`getNextDialogZIndex()` 由当前栈深计算首帧 z-index；`focusTarget()` 仅在 `[data-autofocus]` 仍可恢复焦点时优先，否则回退首个有效可聚焦控件，再回退面板。`Modal` 新增首帧 z、禁用 autofocus 回退、父弹窗 autofocus 失效后的回退三个用例；`dialogStack`、`storeActions` 与新增 `CommandPalette` 组件测试全部通过。
- 文档：`docs/decisions/dialogs.md` 纠正按弹窗类型设定 z 基准与“全部入口均守卫”的表述；store 单飞测试名改为 skipped 语义。
- 已知：主 JS chunk 1,140.70 kB（gzip 373.53 kB），Vite >500 kB 提示保留为后续代码分割事项。

## v0.2.9

日期：2026-12-18

| 项目 | 结果 |
| --- | --- |
| 安装包 | `ApiLite_0.2.9_x64-setup.exe`（6,624,947 bytes，6.32 MiB） |
| SHA-256 | `3033551B5597C3F633F903B078402A0BAD81C6DE21680E96482A84401EB7F3E4` |
| 签名 | `ApiLite_0.2.9_x64-setup.exe.sig`（minisign，436 bytes） |
| 自动化测试 | Rust 114/114、Web 112/112、E2E 15/15（总 241） |
| 构建门禁 | `npm run verify` 通过；`cargo fmt --check` 通过；clippy（RUSTFLAGS=`-D warnings`）通过 |
| 安装验收 | 在 v0.2.8 上 NSIS 静默安装 exit 0；`D:\softs\ApiLite\apilite.exe` ProductVersion/FileVersion=0.2.9，22,917,120 bytes；既有数据目录保留并完成 E2E 回归 |
| 数据库 | `user_version=4`，无 schema 变更 |
| 回滚方案 | 卸载 0.2.9 后重装 0.2.8；数据库保持 v4，无需迁移 |

- 焦点恢复：嵌套确认取消/Escape 后焦点回到父弹窗内原触发按钮；触发元素不可见、禁用、已脱离 DOM 或为 `body` 时不聚焦，回退剩余栈顶弹窗的 `[data-autofocus]`/首个可聚焦控件/面板，再回退主区域。
- 弹窗层级：`dialogStack` 动态 z-index 使栈顶始终最高（普通 50、命令面板 60、确认 70 作为基准，按实际栈序重算）；设置/环境/导入/旧历史/冲突/关闭未保存提示及 toast“查看”入口在有弹窗时拒绝抢占焦点；命令面板仅在无弹窗时打开。
- 快捷键：`handleAppShortcut` 对 Ctrl+K/S/Enter/T/W 在弹窗内仍阻止默认行为但不执行应用动作；E2E 验证设置弹窗内 Ctrl+T 不改变标签页、Ctrl+K 不打开命令面板。
- 单飞与结果：破坏性动作返回 `success`/`failed`/`skipped`；备份恢复/删除/重置使用全局互斥键，不同备份名也不会并发；UI 仅成功时清理草稿/选中，失败保留当前编辑内容。`EnvironmentDialog` 删除失败保留草稿的组件测试通过。
- 组件与 store 测试：`Modal` 7 项（含嵌套焦点回父弹窗、不可恢复回退、动态 z-index 顺序）、`ConfirmProvider` 4 项、`EnvironmentDialog` 1 项；`singleFlight` 4 项、`shortcuts` 4 项、`dialogStack` 4 项、`storeActions` 17 项。
- E2E（15 项）：新增弹窗内 Ctrl+T 守卫、嵌套确认 z-index 递增与焦点回到行内“永久删除”按钮断言；原有 12 项回归通过。
- 已知：主 JS chunk 1,140.75 kB（gzip 373.53 kB），Vite >500 kB 提示保留为后续代码分割事项。

## v0.2.8

日期：2026-12-17

| 项目 | 结果 |
| --- | --- |
| 安装包 | `ApiLite_0.2.8_x64-setup.exe`（6,623,767 bytes，6.32 MiB） |
| SHA-256 | `D451CCA8D3D49926C335F2D56C8D6DE5B52FF5D2EF3DE9B7F621E72CBA78F2EF` |
| 签名 | `ApiLite_0.2.8_x64-setup.exe.sig`（minisign，436 bytes） |
| 自动化测试 | Rust 114/114、Web 95/95、E2E 15/15（总 224） |
| 构建门禁 | `npm run verify` 通过；`cargo fmt --check` 通过；clippy（RUSTFLAGS=`-D warnings`）通过；CI windows 通过 |
| 安装验收 | 在 v0.2.7 上 NSIS 静默安装 exit 0；`D:\softs\ApiLite\apilite.exe` ProductVersion/FileVersion=0.2.8，22,912,512 bytes；既有数据目录保留并完成 E2E 回归 |
| 数据库 | `user_version=4`，无 schema 变更 |
| 回滚方案 | 卸载 0.2.8 后重装 0.2.7；数据库保持 v4，无需迁移 |

- 弹窗与确认：确认框主操作 300 ms 冷却、忽略 `event.detail > 1`、按请求重建；重要备份二次确认双击不删除备份。`Modal` 挂载仅顶层自动聚焦，关闭时优先恢复同层弹窗焦点，否则恢复触发元素或回退 `main[data-app-main]`。
- 全局快捷键：任一层弹窗打开时禁用 Ctrl+K 等全局快捷键，命令面板不能在更高层弹窗上打开；Escape/Tab/遮罩只作用于栈顶。
- 单飞与禁用态：清空历史、删除集合/请求/环境、恢复/删除备份、清空本地数据、旧历史处置在确认后只执行一次；store 层 `clearHistory`/`restoreBackup` 单飞，失败恢复并提示。
- 组件测试（jsdom）：`Modal` 5 项（Tab 陷阱、Escape/遮罩、`dismissible=false`、焦点恢复/回退、嵌套栈顶）与 `ConfirmProvider` 4 项（队列串行、冷却/双击、通知、卸载释放）；store 单飞/快捷键守卫 3 项。
- E2E（15 项）：新增对话框快捷键守卫、二次确认防双击与嵌套确认焦点恢复；原有 12 项回归及历史清空确认通过。
- 已知：主 JS chunk 1,139.42 kB（gzip 373.11 kB），Vite >500 kB 提示保留为后续代码分割事项。

## v0.2.7

| 项目 | 结果 |
| --- | --- |
| 安装包 | `ApiLite_0.2.7_x64-setup.exe`（6,625,815 bytes，6.32 MiB） |
| SHA-256 | `5E04D915C0E4178C8333BC506F9FBAD4E214F888A0B017C45383338A74C9DE21` |
| 签名 | `ApiLite_0.2.7_x64-setup.exe.sig`（minisign，436 bytes） |
| 自动化测试 | Rust 114/114、Web 84/84、E2E 14/14（总 212） |
| 构建门禁 | `npm run verify` 通过；`cargo fmt --check` 通过；`cargo clippy --all-targets`（RUSTFLAGS=`-D warnings`）通过；CI windows 通过 |
| 安装验收 | 在 v0.2.6 上 NSIS 静默安装 exit 0；`D:\softs\ApiLite\apilite.exe` ProductVersion/FileVersion=0.2.7，22,913,024 bytes；既有数据目录保留并完成 E2E 回归 |
| 数据库 | `user_version=4`，无 schema 变更 |
| 回滚方案 | 卸载 0.2.7 后重装 0.2.6；数据库保持 v4，无需迁移 |

- 弹窗契约：所有业务弹窗统一使用 `Modal`（`sm/md/lg/xl/2xl` 尺寸、`align`、`dismissible`、`zLevel`、`ariaLabel`、`footer`），由 `dialogStack` 维护层序、滚动锁与触发焦点恢复；同一时间仅栈顶弹窗响应 Escape/遮罩/关闭，嵌套确认只关闭最上层。
- 确认与通知：新增 `ConfirmProvider`/`useConfirm`，`confirm`（含 danger 语义）与 `notify` 串行排队，卸载时安全释放结果；历史清空改为等待确认后再调用 `clearHistory`，取消、X、遮罩、Escape 均不改变历史。删除环境/集合/请求、旧历史处置、备份恢复/删除/清空数据及变量校验提示均迁移到应用内确认/通知，`window.confirm`/`alert` 与自建 fixed 遮罩清零。
- 弹窗迁移：设置、环境变量、导入、生成代码、WebSocket、集合/变量弹窗、旧历史处置统一尺寸、最大高度、页脚与关闭按钮；导入弹窗页脚移入 footer 插槽；命令面板改为顶层 `Modal(zLevel="palette")` 并保留键盘交互。
- E2E 覆盖（14 项）：其余 12 项回归通过，新增“取消历史清空不生效、确认后才清空”“嵌套确认仅关闭顶层并恢复焦点”“设置弹窗焦点恢复”等场景。
- 已知：主 JS chunk 1,137.08 kB（gzip 372.26 kB），Vite >500 kB 提示保留为后续代码分割事项。

## v0.2.6

| 项目 | 结果 |
| --- | --- |
| 安装包 | `ApiLite_0.2.6_x64-setup.exe`（6,615,981 bytes，6.31 MiB） |
| SHA-256 | `43BFE71E219AF85CA0B3B8289E8E5858EA23646D918841A6C1B97C14F7D36EB9` |
| 签名 | `ApiLite_0.2.6_x64-setup.exe.sig`（minisign，436 bytes） |
| 自动化测试 | Rust 114/114、Web 82/82、E2E 12/12（总 208） |
| 构建门禁 | `npm run verify` 通过；`cargo fmt --check` 通过；`cargo clippy --all-targets`（RUSTFLAGS=`-D warnings`）通过 |
| 安装验收 | 在 v0.2.5 上 NSIS 静默安装 exit 0；`D:\softs\ApiLite\apilite.exe` ProductVersion/FileVersion=0.2.6，22,912,512 bytes；既有数据保留 |
| 数据库 | `user_version=4`，无 schema 迁移；`pre-restore-*` 不参与自动轮转 |
| 恢复演练 | 备份 `apilite-20261216-025219.db` → 调度恢复返回 `pre-restore-20261216-025219-573.db` → 重启后备份列表含该安全快照且应用正常启动 |
| 回滚方案 | 卸载 0.2.6 后重装 0.2.5；v4 库结构未变，回滚前保留 `pre-v4-*` 与 `pre-restore-*` 备份 |

- 变量一致性：`variables_apply` 返回 `{ applied, revision }`；环境/集合/全局编辑器采用 base/draft/remote 合并，双方修改同一 key 时才显示冲突；E2E 覆盖弹窗保存与无冲突更新。
- 隐私契约：metadata 历史不保存 URL/name/headers/body/auth/response/tests/scripts；redacted URL 始终移除 fragment；pending 历史期间拒绝新历史写入。
- 安全与恢复：secret 值级脱敏覆盖原值、percent-encoding、base64、base64url、JSON 转义，短/空白值被拒绝；脚本 prelude 冻结 API 并保守 taint；恢复先创建并校验 `pre-restore-*` 快照，再调度替换；敏感备份后端强制确认。
- 生命周期：HTTP 取消以历史提交为单终界，提交前取消清理临时文件、不写历史且只发一次取消错误；WebSocket 连接表使用 generation，旧任务清理不会删除新连接。
- E2E 覆盖（12 项）：HTTP、变量持久化与草稿冲突、变量校验、URL 历史脱敏、metadata 隐私、备份创建、SSE、HTTP 取消、响应头取消、WS 正常、WS 预算超限、WS 握手取消。

## v0.2.5

| 项目 | 结果 |
| --- | --- |
| 安装包 | `ApiLite_0.2.5_x64-setup.exe`（6,593,258 bytes，6.29 MiB） |
| SHA-256 | `2628F7BD711155A6983CE79052868EFDF642F1F4A663F9B7F24A7C5CF150FD62` |
| 签名 | `ApiLite_0.2.5_x64-setup.exe.sig`（minisign，436 bytes） |
| 自动化测试 | Rust 86/86、Web 42/42、E2E 10/10（总 138） |
| 安装验收 | NSIS 静默安装 exit 0；`D:\softs\ApiLite\apilite.exe` ProductVersion/FileVersion=0.2.5，22,799,872 bytes |
| 数据库 | `user_version=4`；v3 历史迁移为 pending，需显式清空/降级/创建敏感备份后才恢复写入 |
| 回滚方案 | 卸载 0.2.5 后重装 0.2.4；v4 库由 0.2.4 打开前请保留 `pre-v4-*` 备份 |

- 历史隐私：secret 变量解析携带来源/taint；发送仍用真值，历史使用独立安全快照；URL/任意 header/结构化 body 的 secret 哨兵在 redacted 与 metadata 两档均不落库。
- 既有 v3 历史：升级 v4 后旧行进入 pending，首启弹窗提供清空、降级元数据或显式创建 `pre-v4-sensitive-*.db`；备份恢复含旧历史时要求显式确认。
- 变量一致性：环境/集合/全局保存校验 enabled 键非空且唯一（disabled 重复允许），并带 revision 冲突检测；脚本 `variables_apply` 在事务内合并 delta。
- WebSocket：入站 1,000 条 / 8 MiB 超限以 `1009` 关闭；出站每连接累计 8 MiB、单条 4 MiB；握手/响应头等待可取消且只有唯一终态。
- E2E 覆盖：变量脚本持久化、重复键校验、URL/header 历史脱敏、SSE、HTTP 取消、响应头取消、WS 正常/超限/握手取消，共 10 项。
- 发现并修复：Tauri `HttpEvent`/`WsEvent` 结构体变体字段此前按 snake_case 序列化，前端读不到 `envVars`/`environmentId`/`historyId`；现统一 camelCase 并加序列化回归测试。

## v0.2.4

| 项目 | 结果 |
| --- | --- |
| 安装包 | `ApiLite_0.2.4_x64-setup.exe`（6,548,724 bytes，6.25 MiB） |
| SHA-256 | `6019B8523A672836F10A3B41D2C3F4F3DD5B809EC2F6B9454192C039EAED9A0B` |
| 签名 | `ApiLite_0.2.4_x64-setup.exe.sig`（minisign，436 bytes） |
| 自动化测试 | Rust 62/62、Web 30/30、E2E 5/5（总 97） |
| 安装验收 | NSIS 静默安装 exit 0；`D:\softs\ApiLite\apilite.exe` ProductVersion/FileVersion=0.2.4，22,551,040 bytes |
| 数据库 | `user_version=3`，无 schema 变更 |
| 回滚方案 | 卸载 0.2.4 后重装 0.2.3；数据库保持 v3 |

- 变量并发：后端 `variables_apply` 在同一锁/事务内合并 delta；单元测试两个线程写同一环境的不同键，两个键都保留。
- 变量作用域：secret 标记在更新值后保留；global 新增键可写入；目标环境/集合已删除时返回 `false`，前端降级到 runtime 并提示。
- 历史脱敏：`apiToken`/`auth_token`/`clientSecret`/`X-Amz-Security-Token` 等厂商别名不落库；保留 `X-Amz-Date`、`tokenCount` 等非敏感值；测试名称固定为“测试 N”。
- 迁移备份：删除按钮二次确认；普通备份轮转不删除 `pre-v3-*`。
- WebSocket：tokio-tungstenite 库层 `max_frame_size`/`max_message_size`=4 MiB；入站超 1000 条/8 MiB 以 `1009` 关闭；库层 `Capacity` 同样映射为 `1009` 终态。
- 前端预算：中文/emoji 按 UTF-8 字节计，二进制取 `max(size, base64长度)`。
- 搜索：`100%`/`100_` 按字面量匹配，不再当通配符。

## v0.2.3

| 项目 | 结果 |
| --- | --- |
| 安装包 | `ApiLite_0.2.3_x64-setup.exe`（6,527,371 bytes，6.22 MiB） |
| SHA-256 | `FF519231D30BA186F873A2A736F5259288BC018EF186B67703012B9A33505A4A` |
| 签名 | `ApiLite_0.2.3_x64-setup.exe.sig`（minisign，436 bytes） |
| 自动化测试 | Rust 55/55、Web 28/28、E2E 5/5 |
| 安装验收 | NSIS 静默安装 exit 0；`D:\softs\ApiLite\apilite.exe` ProductVersion=0.2.3 |
| 数据库 | `user_version=3`，无 schema 变更；迁移备份不自动轮转 |
| 回滚方案 | 卸载 0.2.3 后重装 0.2.2；数据库保持 v3（v0.2.2 已支持 v3，无需降级） |

- 变量 delta/tombstone：预请求 `set/unset` 与 Tests 共享同一执行作用域，`unset` 后 `get` 为 undefined；Tests 异常不落变量。
- 环境写回：Done 携带发送时 `environmentId`；请求期间切换环境不会写错，环境被删除时降级 runtime 并提示。
- 历史脱敏：URL userinfo、代理凭据、`x-access-token`/`x-client-secret`、脚本源码与测试错误文本均不落库。
- WebSocket：入站 1000 条 / 8 MiB 限量、200 条 / 256 KiB / 50 ms 批量；二进制先解码后校验 4 MiB。
- 备份：`pre-v3-*.db` 标记迁移前且不可自动清理；常规备份仅轮转 `apilite-*.db`。

## v0.2.2

| 项目 | 结果 |
| --- | --- |
| 安装包 | `ApiLite_0.2.2_x64-setup.exe`（6,522,760 bytes，6.22 MiB） |
| SHA-256 | `55C363E6761A288DF139EA043A53E8F46EF695BB6EDF5786353BBCB95AE7128F` |
| 签名 | `ApiLite_0.2.2_x64-setup.exe.sig`（minisign） |
| 自动化测试 | Rust 41/41、Web 24/24、E2E 5/5 |
| 数据库 | `user_version=3`；v2→v3 迁移前 `pre-v3-*.db` |

- 迁移验收：用 v2 备份（`apilite-20261208-034359.db`，5 条历史）替换当前库，安装 0.2.1 测试构建并启动；启动后 `user_version=3`、history=5，生成 `pre-v3-20261209-022438.db`。
- 更新验收：0.2.1 测试构建使用本地 feed（`http://127.0.0.1:5900/latest.json`）检查更新，显示“新版本 v0.2.2”；点击“下载并安装”后应用退出、安装器接管并自动重启，`apilite.exe` 版本变为 0.2.2。
- 更新前备份：`apilite-20261209-022705.db`；更新后 `user_version=3`、history=5、environment=1。
- 截图：`shots/update-022-available.png`。
- 测试用的 `tauri.updatetest.conf.json`、0.2.1 测试安装包与临时脚本已删除，不纳入发布。

## v0.2.1 更新源切换

| 项目 | 结果 |
| --- | --- |
| 安装包 | `ApiLite_0.2.1_x64-setup.exe`（6,407,514 bytes，6.11 MiB） |
| SHA-256 | `992A10AD2EE0D651E8466D67F286738A202B545A2E62AA95ABF46BDEB0B28575` |
| Updater endpoint | `https://github.com/anncfei/api-lite/releases/latest/download/latest.json` |
| 发布资产 | exe、`.sig`、`latest.json`、`SHA256SUMS` |
| feed 安装包 URL | `https://github.com/anncfei/api-lite/releases/download/v0.2.1/ApiLite_0.2.1_x64-setup.exe` |

- `scripts/release.ps1` 默认生成 GitHub Release 地址；本地更新测试仍用 `APILITE_UPDATE_BASE_URL`。
- 0.2.0 的 endpoint 是占位地址，需手动安装一次 0.2.1 后才能自动更新。
- 发布时必须把 `latest.json` 上传到最新 Release；`releases/latest` 会跟随最新 Release。

## 构建

| 项目 | 结果 |
| --- | --- |
| 安装包 | `src-tauri/target/release/bundle/nsis/ApiLite_0.2.0_x64-setup.exe` |
| 大小 | 6,405,021 bytes（6.11 MiB） |
| SHA-256 | `B50F1947D30F08E54EB659AB7BCCF8D20D8BCEC27E2BCEE181E11845B0F79D3C` |
| 签名 | `ApiLite_0.2.0_x64-setup.exe.sig`（Tauri minisign） |
| 本地 feed | `release/feed/latest.json` + `versions.json` |
| 安装方式 | NSIS per-user，无 UAC；安装目录默认 `%LOCALAPPDATA%\ApiLite` |

## 自动化测试

| 测试 | 结果 |
| --- | --- |
| `npm run typecheck` | 通过 |
| `npm run test:web` | 30/30 通过（request 11、variables 4、curl 3、codegen 3、store 9） |
| `npm run test:rust` | 62/62 通过（HTTP、WebSocket、脚本、DPAPI、存储/搜索、路径、迁移/备份） |
| `cargo fmt --check` | 通过 |
| `cargo clippy --all-targets` | 0 warnings |
| `npm run build:web` | 通过（CSS 51.97 kB / JS 1,104.72 kB，gzip 362.57 kB） |
| `npm run test:e2e` | 5/5 通过（HTTP、变量持久化、SSE、取消、WebSocket） |

## v0.2.0 回归重点

- 脚本：`pm.response.text()`/`json()` 返回真实响应，非法 JSON 抛错，`pm.response.reason()` 可用。
- GraphQL：variables 解析一次，空 variables 默认 `{}`；无效 variables 显式报错。
- Content-Type：显式 `application/json`、自定义 multipart boundary 不被覆盖。
- 错误终态：流读取失败/300 MB 超限/取消均只发一次错误事件，不追加 Done；前端忽略迟到事件。
- 编码：UTF-8 BOM、UTF-16 BOM、GB18030 响应可正确预览。
- 临时文件：文本响应结束即删除；二进制/超限保留；关闭标签与设置页可清理；启动清理 24 小时前残留。
- 集合 secret：`collections.data` 中为 `dpapi:` 密文（含文件夹变量）；v1 库迁移前生成 `backups/pre-v2-*.db`。
- 数据安全：备份恢复只接受 `backups` 目录内的 `.db`；`reveal_file` 仅允许数据目录内路径。
- 稳定：客户端池 LRU 8；SSE 50 ms 合并刷新；关闭未保存标签二次确认；删除集合级联关闭标签。

## 更新验收（已执行）

1. 安装 v0.1.2（默认安装目录 `%LOCALAPPDATA%\ApiLite`），再覆盖安装 v0.2.0 安装包：版本 0.2.0，数据保留。
2. 为验证应用内升级，构建 v0.1.3 测试包（`tauri.updatetest.conf.json`，本地 feed + 0.1.3），安装后启动。
3. 设置 → 更新 → 检查更新，提示“新版本 v0.2.0”，并显示 CHANGELOG。
4. 点击“下载并安装”：自动创建备份 `apilite-20261208-034359.db`，下载约 6.11 MB，被动安装器接管，应用自动重启。
5. 更新后 `apilite.exe` FileVersion/ProductVersion = 0.2.0，UI 状态栏显示 v0.2.0。
6. 数据保留：collections=1、requests=1、environments=1、history=5；`PRAGMA user_version=2`。
7. 截图：`shots/update-020-available.png`、`shots/update-020-installing.png`、`shots/installed-020-main.png`。
8. 测试配置与 0.1.3 产物不纳入发布；0.2.0 发布包仍是占位 endpoint，0.2.1 起改为 GitHub Release（见上节）。

## E2E

`npm run test:e2e` 对安装版窗口执行 4 条链路，全部通过：HTTP、SSE 流式、取消请求、WebSocket 收发。截图 `shots/e2e-smoke.png`。

## 已知限制

- 更新为完整安装包；Tauri Updater 不提供 blockmap/字节级差分。当前包约 6.11 MiB。
- 安装包未做 Windows Authenticode 签名，SmartScreen 会提示。
- 仅 Windows x64；OAuth2、证书、HTTP/3、Runner/CLI 尚未实现。
- 更新源为静态 `latest.json`，不支持灰度/分渠道。
- 手动响应编码选择未提供，当前自动识别 UTF-8/GB18030。
