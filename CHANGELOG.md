# Changelog

## [0.3.2] - 2027-01-02

- **统一 Windows 报告目标等价路径校验（2027-01-02）**：新增 `report::report_path_key`，在父目录可解析时 canonicalize 父目录，再统一分隔符、大小写并折叠 `.`/`..` 词法别名；CLI 的 `--json`/`--junit`/`--html` 参数校验、`runner_service::start_with_reports` 与最终报告写盘共同复用该键。此前 CLI 只比较 `PathBuf`，桌面服务却使用词法归一，导致 Windows 上 `--json same-report.out --html SAME-REPORT.OUT`（或 `/./` 别名）可能在 CLI 中通过前置检查并尝试执行；现在 CLI 以退出码 2 在读取工作区/发送请求前拒绝，服务仍以 `runner_report_duplicate` 拒绝且不占用运行，最终写盘层也不会让同一次运行的多个目标覆盖同一文件。硬链接或同一已存在文件的其它名称不在此词法校验范围内；仅解析父目录的真实路径，不会创建报告。新增报告契约与 CLI 契约回归各 1 项；不新增依赖、不改数据库 schema、Runner 执行语义、报告格式或发布/签名配置。本地 `npm run verify`：Web **136/136**、Rust **179**（127 单测 + 15 内核 + 7 CLI + 6 请求构造 + 17 报告/进度 + 7 服务），合计 **315**；加既有安装 E2E 16 项共 **331**。

## [0.3.1] - 2027-01-01

- **HTML 报告、CLI `--html` 与三分支报告提交（2027-01-01）**：在共享报告模块新增自包含 HTML 报告；`apilite-cli run --html <path>` 与桌面 Runner 的 HTML 保存路径复用同一写出边界。JSON/JUnit 的目标、回滚与错误语义保持不变，新增可选 `htmlPath` / `html_path` 后，同一运行的 JSON、JUnit、HTML 目标必须在开始前互不相同（Windows 词法等价路径拒绝），写入在终态可观察前提交，任一目标失败则恢复所有已存在目标并返回 `reportCommitted=false`、`status=error`、退出码 4。HTML 无脚本、无外部资源、响应式布局并内联样式，声明 `default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'` 的 CSP；所有动态文本转义并剔除非法控制字符，只呈现既有报告中的脱敏/截断元数据、用例、断言和响应摘要，不呈现响应预览、请求头/请求体、脚本源码或原始错误；仍受 16 MiB 报告上限约束。桌面 Runner 增加第三个原生保存目标与重复路径提示，CLI、服务、报告契约和真实安装包 E2E 脚本同步覆盖三格式。版本号同步为 `0.3.1`；不改数据库 schema、依赖、Runner 执行语义、脚本持久化、报告 JSON/JUnit 字段。本地 `npm run verify` 通过：Web **136/136**（19 文件）、Rust **177**（127 单测 + 15 内核 + 6 CLI + 6 请求构造 + 16 报告/进度 + 7 服务契约），合计 **313**；fmt 与 clippy（`-D warnings`）通过。
- **发布验收（2027-01-01）**：PR #26 合并提交 `3400b744e8384ffed8eb2f5f6be08f76116cb182`，CI run `53007317613` 全绿（8m43s）；annotated tag `v0.3.1`（tag 对象 `6941c9659141883977909f2a6e23c9a6a90ca210`）指向该提交。tag 后 `npm run release` 最终构建安装包 **9,807,857 B**（SHA-256 `11169C6F2D82FA1065637FE40427253A844AA386F5285D4EA23F35063BA4E147`）与 CLI **8,971,264 B**（SHA-256 `F94CD6890FAB3C0AA0A4D384FFF8AC95C0476878F3C8BC2D4E0388EF64A62C64`）；静默安装 exit 0，`ProductVersion`/`FileVersion=0.3.1`。在最终安装包上 `npm run test:e2e`（16 条旧桌面链路，`E2E_OK`）与 `npm run test:e2e:runner`（6 组，`RUNNER_E2E_OK`）通过；GitHub Release 非草稿/非预发布，5 个资产均 `uploaded`，公开下载的安装包、CLI、`latest.json`、`SHA256SUMS` 与最终产物字节一致，最新更新清单为 `0.3.1`。详见 `docs/verification.md`。

## [0.3.0] - 2026-12-31

ApiLite v0.3.0 正式发布：在既有请求调试之上加入共享 Rust Runner 内核、按需加载的桌面“Runner 批量运行”界面，以及可供 CI 使用的 `apilite-cli run`。本版安装包 `ApiLite_0.3.0_x64-setup.exe`（9.34 MiB）随 GitHub Release 发布，CLI 另以 Windows x64 可执行文件 `apilite-cli.exe` 同页发布；不改变数据库 schema，不持久化 Runner 脚本写入或跨进程运行历史。

- **v0.3.0 发布验收（2026-12-31）**：`package.json`、`package-lock.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock` 与 `src-tauri/tauri.conf.json` 版本同步为 `0.3.0`；`src-tauri/Cargo.toml` 添加 `default-run = "apilite"`，修复新增 CLI 二进制后发行构建无法选择桌面主二进制的问题。`npm run verify` 通过：Web **136/136**（19 文件）、Rust **175**（127 单测 + 15 内核 + 6 CLI + 6 请求构造 + 14 报告/进度 + 7 服务契约）、Vite 生产构建成功。安装候选并启动真实应用后，旧桌面回归 `npm run test:e2e`（`E2E_OK`，16 条链路）与新增 `npm run test:e2e:runner` 全部通过：Runner 对话框的真实通过/断言失败/取消运行、终态与进程内历史，真实 Tauri 命令写 JSON/JUnit、拒绝泄漏哨兵、报告写失败不替换旧目标、重复报告目标前置拒绝，以及重新打开后的历史刷新。CLI 产物位于 `src-tauri/target/release/apilite-cli.exe`，并随 Release 单独发布。**边界：** 文件上传/multipart/二进制/GraphQL body、OAuth2、完整 `pm.*`、跨进程运行历史与 `persistScriptWrites` 持久化仍未实现并显式拒绝；报告只写入用户显式选择的本地路径；CLI 只接受 `WorkspaceSnapshot` JSON，不是 Postman/OpenAPI 导入器。以下 A–I 开发切片条目保留当时未发布的里程碑状态，最终交付状态以本节为准。

- **Runner 报告写入与最近运行摘要接入（切片 I，2026-12-31，未发布）**：`src-tauri/src/runner.rs` 的 `RunResult` 增加 `report_committed`，仅在报告边界成功完成或明确无报告目标时由 `report::commit_run_report` 置为成功；JSON/JUnit 报告本身不增加该运行态字段。`src-tauri/src/runner_service.rs` 增加 `RunnerReportOptions`、`start_with_reports` 与 `history()`：开始前同步校验空路径、无文件名与重复目标，Windows 下按大小写、斜杠与词法等价规范化判断，失败不占用运行、不启动 worker；worker 在内核结束后、终态可观察前提交报告并写入进程内 `RecentRunHistory`（最新在前、最多 50 条、不含用例明细或错误正文）。报告写失败保持旧目标不被替换，结果以 `reportCommitted=false` 可读，并标记 `status=error`/退出码 4/`report_write_failed`、记录失败摘要；无报告目标时也提交无写盘边界并记录摘要。`src-tauri/src/commands.rs` 的 `runner_start` 接受可选 `reports`，新增并注册 `runner_history`；`src-tauri/src/cli.rs` 的报告路径改为复用 `commit_run_report`，不写运行历史。前端 `src/lib/ipc.ts`、`src/types.ts` 与 `src/components/RunnerDialog.tsx` 增加 JSON/JUnit 保存路径选择、清除与重复目标前端提示，开始运行时传递目标；终态明确展示“报告已提交”或“报告写入失败”及退出码，并在弹窗底部展示当前进程最近运行的脱敏摘要（挂载、运行标识或阶段变化时刷新，读取失败显式提示）。`runner_service_contract.rs` 新增 3 项服务契约（成功提交双目标并只记一次历史、写失败终态与历史、非法/重复目标前置拒绝），`RunnerDialog.test.tsx` 新增 3 项组件测试（目标与已提交结果/记忆历史、写失败错误终态、重复目标阻断）。`npm run verify` 通过：Web **136/136**（19 文件）、Rust **175**（127 单测 + 15 内核 + 6 CLI + 6 请求构造 + 14 报告/进度 + 7 服务契约）、Vite 构建成功；fmt、clippy `-D warnings` 与已安装 v0.2.10 的 16 项旧桌面 E2E 通过，合计 **327**。**边界：** 历史仅当前进程内存，重启清空，不持久化脚本变量或 `persistScriptWrites`；GUI 报告只经用户显式选择的本地路径写出，不对 `WorkspaceSnapshot` 新增字段；未做真实 WebView/安装包中的 Runner/报告/历史动态验收，E2E 不证明这些能力已随 0.2.10 安装包交付；版本号、依赖、SQLite schema、打包/签名配置未变，未构建或发布安装包，v0.3.0 仍未发布。
- **按需加载 Runner UI 与前端 IPC（切片 H，2026-12-30，未发布）**：新增 `src/components/RunnerDialog.tsx`（`App.tsx` 通过 `React.lazy`/`Suspense` 仅在打开弹窗时加载）与 `src/lib/runnerWorkspace.ts`，把当前集合、已保存请求、环境和全局变量投影为内核 `WorkspaceSnapshot`。`src/types.ts` 补齐 Runner 计划、结果、进度快照与失败类型；`src/lib/ipc.ts` 接入 `runner_start`/`runner_poll`/`runner_cancel`；`src/store.ts` 增加 `runnerOpen/setRunnerOpen`，`CommandPalette` 增加“运行集合”入口。Runner 对话框支持集合/环境、请求选择、迭代、失败策略、最大尝试、重试间隔、运行超时、捕获策略与并发固定为 1 的校验；每次运行开始时由当前 store 构造一次不可变快照，随后运行/取消期间锁定配置与关闭，按有界进度快照轮询，明确展示取消中、运行失败、终态汇总/警告、失败断言和脱敏响应预览。结果只保存在当前窗口，不写报告文件、历史、数据库或脚本变量（`persistScriptWrites=false`、`reportCommitted` 未接入）。新增 `runnerWorkspace.test.ts` 2 项投影测试、`RunnerDialog.test.tsx` 5 项组件状态机测试，并扩展 `CommandPalette` 测试（现 6 项）。`npm run verify` 通过：Web **133/133**（19 个文件）、Rust **172**、Vite 生产构建成功，Runner 弹窗拆为独立 chunk（19.92 kB，gzip 6.12 kB），主入口 gzip 仅增约 1.2 kB；fmt、clippy `-D warnings` 与已安装 v0.2.10 的 16 项 E2E 旧桌面回归通过，总计 **321**。**边界：** 本轮未做真实 WebView/已安装包调用新命令的动态验收，E2E 不证明 Runner UI 在 0.2.10 安装包中可用；未实现 `reportCommitted`/持久化/跨进程历史、文件上传、二进制/GraphQL body 或 OAuth2；未改版本号、依赖、schema、打包/签名配置，未构建或发布安装包；完整 v0.3.0 最小可交付仍待后续验收与发布切片。
- **Tauri Runner 适配器切片 G：后台运行服务与三个命令（2026-12-29，未发布）**：新增 `src-tauri/src/runner_service.rs`（`lib.rs` 导出 `pub mod runner_service`），提供进程内 `RunnerService`：开始前同步校验计划；同一时间最多一个运行，忙时返回 `runner_busy`；终态后可用新运行替换并递增 `runId`；`poll` 以 `runId` 识别当前运行，替换后的旧 ID 返回 `runner_not_found`，不串用另一轮的数据；`cancel` 只设置共享内核的取消令牌并幂等返回 `accepted`，不自行制造终态；worker 中复用与 CLI 相同的受限 HTTP 传输、`execute_plan_with_progress`、有界 `RunProgress` 和同一时钟，通过 `catch_unwind` 将意外 panic 收敛为稳定的 `runner_panic`/退出码 4（不复制 panic 文本），正常返回同一内核 `RunResult`，配置类错误返回内核退出码；服务及单个运行的 drop 会取消并 join worker，`AppState` 新增 `Arc<RunnerService>`，窗口关闭与进程退出时调用 `cancel_all`。`commands.rs` 注册异步命令 `runner_start(plan, workspace)`、`runner_poll(run_id)`、`runner_cancel(run_id)`，避免计划校验、结果快照及序列化占用原生事件循环；`cli.rs` 仅公开同一 `ReqwestTransport` 的 crate 内工厂，`runner.rs` 仅增加 `validate_run_plan` 封装，不复制执行或脱敏规则。新增 `src-tauri/tests/runner_service_contract.rs` 4 项服务契约测试：正常完成/进度终态/取消幂等，忙态/取消/替换后旧 ID 失效，无效计划不创建 worker 且不消耗编号，worker panic 收敛为失败且不泄露负载；`npm run verify` 全绿，Web 125 + Rust 172（127 单测 + 15 内核 + 6 请求构造 + 14 报告/进度 + 6 CLI + 4 Runner 服务契约）+ E2E 16 共 **313** 项；fmt/clippy `-D warnings` 通过。**边界：** 本轮只完成后端适配器；前端 IPC 类型、轮询/取消交互与按需加载的 Runner UI 尚未接入，`runner_start` 只返回 `runId`，尚未接入报告写出、`reportCommitted`、`persistScriptWrites` 持久化或跨进程历史；未改版本号、依赖、schema、打包/签名/更新配置，未构建或发布安装包；E2E 只验证已安装 v0.2.10 旧桌面功能无回归，不证明新命令已被 UI 调用。
- **内核/适配器切片 F：有界进度观察、报告提交与最近运行摘要（2026-12-28，未发布）**：新增 `src-tauri/src/runner_progress.rs`（`lib.rs` 导出 `pub mod runner_progress`）提供线程安全的 `RunProgress` 有界环缓冲：默认容量 256、上限 1024（越界夹取），`RunStarted`/`CaseStarted`/`RetryScheduled`/`CaseFinished`/`RunFinished` 仅含计划数、稳定用例 ID、状态、尝试次数、闭集原因和摘要等安全字段，不含请求/响应、预览、脚本文本、警告或原始错误；`snapshot`/`drain`/`latest` 可读取单调递增序列号与丢弃计数，新运行重置缓冲，慢消费者只导致最旧事件被丢弃且不阻塞内核。`runner.rs` 新增 `execute_plan_with_progress`，保持原 `execute_plan` 结果不变。`report.rs` 新增 `RecentRunSummary` 与进程内、最新在前的 `RecentRunHistory`（硬上限 50，只含运行元数据与计数，不持久化）；`write_report_files` 改为先完成渲染/校验/暂存，再逐个切换目标并在中途失败时恢复原文件、清理临时文件；`commit_run_report` 仅在写出成功时返回 `Ok(RunReport)`，报告写失败会令结果 `status=error`/退出码 4/`report_write_failed`、保留原 cases/summary，并在提供历史时记录失败摘要。新增 `runner_progress.rs` 3 项单测与 `tests/runner_report_contract.rs` 10 项真实内核契约（FLOW-04 生命周期与安全字段、慢消费者只丢旧事件、预取消/无效配置、提交成功与失败、空目标、55 条摘要只保留最新 50 条、多目标中途失败回滚、重复目标拒绝）。**边界：** 仍为库内 API，无 Tauri 命令、GUI Runner、CLI 接入或前端改动；`reportCommitted` 适配器字段、`persistScriptWrites` 持久化与跨进程历史未实现；未改版本号、依赖、schema 或打包/签名配置，未打 tag、未发布。新增 13 项测试；`npm run verify` 实际通过 Web 125 + Rust 168（127 单测 + 15 内核契约 + 6 CLI 契约 + 6 请求构造契约 + 14 报告契约）= 293，加已安装 v0.2.10 基线 E2E 16 共 **309**；fmt/clippy `-D warnings` 通过。完整 v0.3.0 最小可交付（含 Runner UI、全量验收与发布）未完成前不发布。
- **内核/适配器切片 E：CLI `run` 最小闭环（2026-12-25，未发布）**：新增 `src-tauri/src/cli.rs`、`src-tauri/src/bin/apilite-cli.rs` 与 `src-tauri/tests/cli_contract.rs`（`lib.rs` 导出 `pub mod cli`）。`apilite-cli run --workspace <path|-> --collection <id>` 读取本地 `WorkspaceSnapshot` JSON（或 stdin）并调用同一 `execute_plan` 内核；支持 `--environment`、可重复 `--request`、`--iterations`、`--failure-policy`、`--max-attempts`、`--delay-ms`、`--run-timeout-ms`、`--capture`、`--preview-bytes`、`--var KEY=VALUE`、显式 `--inherit-process-env`、`--summary-only` 与 `--json`/`--junit` 报告。退出码复用 0 通过、1 断言/请求失败、2 用法/加载/配置、3 取消、4 内部/报告/输出失败；报告写失败会先在 stderr 输出脱敏诊断，再以 `status=error`/退出码 4 结束。stdout 默认每物化用例一行脱敏状态加两行汇总，每行上限 512 字节、进度总量上限 4 MiB；stderr 上限 1024 字节，workspace 输入上限 64 MiB。默认不继承进程环境变量、不读取系统代理/Cookie、不跟随重定向、不持久化脚本写入；CLI 的 reqwest 传输复用 `RunnerTransport` 同步边界，在途请求与响应体读取可取消，响应硬上限沿用 300 MiB。**边界：** 只接受 `WorkspaceSnapshot` JSON，不是 Postman/OpenAPI 导入器；仅 Windows x64 源码二进制，未打包进 v0.2.10 安装包；无 GUI Runner/Tauri 命令、`reportCommitted`、`persistScriptWrites` 或最近运行摘要；不支持 multipart/文件上传/二进制/GraphQL body/OAuth2。新增 6 项真实二进制与真实本机回环 HTTP 集成测试（通过输出追删敏感值、失败/配置/报告写失败退出码、帮助与 `--summary-only`）及 6 项 CLI 模块单测；`npm run verify` 全绿：Web 125 + Rust 124 单测 + 15 既有内核契约 + 6 CLI 契约 + 6 请求构造契约 + 4 报告契约 = 155，加 E2E 16 共 **296** 项；fmt/clippy `-D warnings` 通过。E2E 仍只对已安装 v0.2.10 基线回归。完整 v0.3.0 最小可交付（含 Runner UI、全量验收与发布）未完成前不发布、不打 tag。
- **内核切片 D：JSON/JUnit 报告、统一 taint 与报告写失败退出码（2026-12-24，未发布）**：新增 `src-tauri/src/report.rs`（`lib.rs` 导出 `pub mod report`），把内存 `RunResult` 转为 ADR-0005 §6.1/§6.2 的报告契约：`RunReport::from_result` 按固定字段顺序序列化 `schemaVersion`（`apilite.runner.report/v1`）、`runId`、UTC 毫秒 `startedAt`/`finishedAt`、`durationMs`、`status`、`exitCode`、`plan`（不含 `runtimeVariables`）、`termination`、`summary`、`cases`、`warnings`；`to_junit_bytes` 输出固定 JUnit XML（testsuites/testsuite 计数、`apilite.<collectionId>` 类名与 `<requestId>#<iteration>.<occurrence>`、三位小数耗时、保留 status/exitCode 的 properties、failure/error/skipped 映射、XML 1.0 转义并剔除非法控制字符、不含响应预览）；`MAX_REPORT_BYTES`=16 MiB，超限返回 `report_write_failed` 而不是截断；`write_report_files` 先渲染并校验全部目标，再以同目录临时文件 + rename 原子替换，临时文件失败即清理。`src-tauri/src/runner.rs` 统一自由文本脱敏：tainted 用例的断言名、断言错误与 `error.message` 替换为 `[REDACTED: secret read]`；warnings 与未 taint 文本先按已知 secret 变体擦除再按 UTF-8 边界截到 1024 字节；`ErrorInfo.message` 始终序列化为 `null` 或文本。`RunResult::mark_report_write_failed` 将结果置为 `status=error`、退出码 4、`termination.reason=report_write_failed` 并保留原 cases/summary。新增 `src-tauri/tests/runner_report_contract.rs` 4 项集成测试（启用 REPORT-01–03 真实内核 + JSON/JUnit 落盘 + sentinel 扫描，REPORT-04 缺父目录写失败，超限 JSON 拒绝而 JUnit 仍可渲染，skipped/cancelled 与 XML 转义）及 `report.rs` 4 项单测。**仍仅为库内 API：无 Tauri 命令、CLI 或 GUI Runner 入口，无最近运行摘要、`reportCommitted`、`persistScriptWrites` 持久化；不改版本号、依赖、数据库 schema、打包/签名配置，不构建或发布安装包。** 测试总数 284（Web 125 + Rust 118 单测 + 15 项既有内核集成 + 6 项请求构造契约 + 4 项报告契约 + E2E 16；E2E 对已安装 v0.2.10 基线复验，不证明新内核接入）。
- **内核切片 C：请求构造广度与敏感值边界（2026-12-23，未发布）**：`src-tauri/src/runner.rs` 扩展 `RunnerRequest` 与执行内核的请求构造：支持 body 的 `none` / `raw` / `json` / `xml` / `html` / `urlencoded`（含默认 Content-Type、字段启用标记、变量与动态变量解析、模板最多 10 层），认证的 `none` / `basic` / `bearer` / `apikey`（header 或 query，query 值按 form-urlencoded 规则编码），以及有序 Cookie 合并为单一请求头并拒绝空名/分号 CRLF 等非法键值；`$guid`、`$randomUUID`、`$timestamp`、`$isoTimestamp`、`$randomInt`、`$randomAlphaNumeric`、`$randomBoolean`、`$randomEmail`、`$randomFirstName`、`$randomLastName`、`$randomCity`、`$randomCountry`、`$randomPhoneNumber` 沿用前端变量集合的取值形状，显式作用域值仍优先于同名动态变量，未知占位符保留原样。发送前将凭据派生值纳入脱敏集，实际传给传输层的请求与 `observedRequests` 分离：后者复制并脱敏（URL/header/body 中的秘密变体替换为 `[REDACTED]`），不把原始凭据回传或改写传输输入；显式捕获预览继续脱敏。文件/表单多部分/二进制/GraphQL body 与 OAuth2 等未实现认证在执行前显式拒绝，不静默丢字段。新增 `src-tauri/tests/runner_request_contract.rs` 6 项真实内核集成测试（覆盖 body、auth/query、Cookie、动态变量作用域、observed/preview 脱敏与拒绝零传输）。**仍仅为库内内核，无 body 文件上传、OAuth2 授权流、自由文本 taint 统一替换、warnings 之外的报告输出、JSON/JUnit 落盘、`persistScriptWrites`、GUI/CLI 入口；不改版本号、依赖、数据库 schema、打包/签名配置，不构建或发布安装包。** 测试总数 276（Web 125 + Rust 114 单测 + 15 项既有内核集成 + 6 项请求构造契约 + E2E 16；E2E 对已安装 v0.2.10 基线复验，不证明新内核接入）。
- **内核切片 B：流程控制、取消/时间守卫与迭代语义（2026-12-22，未发布）**：`src-tauri/src/scripts.rs` 的脚本 prelude 新增 `pm.execution.setNextRequest(string|null)` 与旧别名 `postman.setNextRequest`，通过 `ScriptRunnerControl` 将控制意图交给真实内核（对现有交互式调试结果 `serde(skip)`，不改前端发送链路）。`src-tauri/src/runner.rs` 实现 `setNextRequest` 的 requestId 优先与显示名唯一回退，未知/歧义目标记为 `next_request_not_found`/`next_request_ambiguous` 控制错误并保持默认游标，`null` 以 `next_request_stop` 正常提前结束；重访递增 occurrence；失败尝试的流程被丢弃，只有最终通过/失败的尝试生效。旧别名每次运行只产生一条结构化 `RunWarning`（`legacy_postman_api`）。`delayMs` 与 `runTimeoutMs` 现在真实生效：用例之间通过可注入 `RunnerClock::wait_ms` 等待（首条前与末条后不等待），总预算覆盖等待与在途请求；`SystemClock` 以可停止的截止守卫取消超时运行，在途用例超时成为 `run_time_limit` 错误、剩余用例为 skipped，显式取消优先并返回退出码 3；重试间隙取消也会阻止下一次发送。运行时循环受 10000 用例硬上限约束，达到上限后以 `case_limit`/退出码 1 终止。lib 导出 `RunDeadlineGuard`，时钟默认等待与默认截止钩子保持可测试。集成测试增至 15 项：启用 `FLOW-01`–`FLOW-04`、`ERR-03` 的真实 QuickJS/内核路径（18 个夹具场景中启用 10 个行为场景与 4 个配置拒绝，剩余 4 个 REPORT 场景仍未启用），并新增延迟等待/预算停在间隙、运行时 10000 用例上限、重试间隙取消、真实时钟在途超时/在途取消、失败重试丢弃流程、未知目标控制错误、bail 优先于 stop 等 8 项边界测试。**尚未交付**完整 body/auth/cookie 请求构造、taint 自由文本统一替换、报告 JSON/JUnit 落盘、`persistScriptWrites`、Tauri 命令、CLI 与 GUI Runner 入口；本次不改版本号、不发版，测试总数 270（Web 125 + Rust 114 单测 + 15 项内核集成 + E2E 16）。
- **内核第一切片（2026-12-21）**：新增 `src-tauri/src/runner.rs`，由真实 Rust 内核与现有 QuickJS 沙箱执行计划校验、四层变量/tombstone/模板解析（最多 10 层）、method/url/headers 请求构造与预请求脚本改写、断言捕获、当次尝试隔离与最终尝试提交、重试重置、`bail`/取消后的 skipped 物化、稳定 ID、内存结果/摘要与退出码 0/1/2/3，以及私有响应摘要/显式捕获预览的基础脱敏。新增 `src-tauri/tests/runner_contract.rs` 7 项集成测试：通过 mock 传输与固定时钟启用 `VAR-01`、`ASSERT-01/02`、`ERR-01/02` 及 `CONFIG-01–04`，并覆盖模板环、重试作用域隔离、bail、默认值与错误路径零请求；`junit`、`reportCommitted`、`persistenceMutations` 不在本切片观察范围。**尚未接入 UI/CLI 或写报告；`setNextRequest`、`delayMs`/`runTimeoutMs` 执行期强制、完整请求 body/auth/cookie、taint 自由文本统一脱敏、持久化与报告序列化仍待后续切片。**
- **契约与夹具首切片（2026-12-20 已合并）**：
- 新增 `docs/decisions/runner.md`：确定 GUI/CLI 共享执行内核的职责边界、确定性用例/断言 ID、变量作用域与失败回滚、迭代/`setNextRequest`/失败策略/单飞顺序模型、取消终态、JSON/JUnit 报告字段与摘要/截断/hash、稳定退出码 0–4、秘密脱敏/taint、资源硬上限，以及脚本/CLI 的安全默认值与后续切片映射。
- 新增 `tests/fixtures/runner/`：6 个 suite、18 个场景、12 个需求编号、41 项 future checks；`README.md` 规定夹具 schema、逐层部分匹配与数组精确匹配语义，行为覆盖变量优先级、断言、失败/取消/重试/bail/迭代、报告写盘失败与合成 sentinel 脱敏，以及 `NO_CASES`、`PLAN_TOO_LARGE`、`UNSUPPORTED_CONCURRENCY`、`INVALID_PLAN` 四类配置拒绝。
- 新增 `src/lib/__tests__/runnerContract.test.ts` 4 项契约数据自检：manifest/fixture 双向需求映射、脚本数据可解析、拒绝向量零副作用与运行时摘要/JUnit 派生一致性、REPORT-03 期望输出不含合成秘密。前端单测为 125（17 个文件）；加入内核集成测试后总测试 262（Web 125 + Rust 114 单测 + 7 项内核契约集成测试 + E2E 16）。

## [0.2.10] - 2026-12-19

命令面板回归与弹窗首帧层级、焦点回退纠正：关闭 v0.2.9 复审留下的 1 个 P1、2 个 P3 与 2 个文档/测试命名项，不改变后端和数据库 schema。

- 命令面板：`CommandPalette.run()` 改为先执行动作、在 `finally` 中关闭面板；打开设置/管理环境变量/导入 cURL·HAR·Postman 时 `commandOpen` 仍为 true，store 原子关闭面板并打开目标弹窗，不再被弹窗栈守卫静默丢弃。新建请求、打开请求与主题切换行为不变。
- 弹窗首帧层级：`dialogStack` 导出 `getNextDialogZIndex()`（`50 + 10 × 当前层数`），`Modal` 以懒初始化 `useState(getNextDialogZIndex)` 取得首帧 z-index，后续层级变化仍由订阅同步。
- 焦点回退：`Modal` 统一 `focusTarget()`，只在仍可恢复焦点的 `[data-autofocus]` 中选首选目标（排除禁用、`aria-disabled`、隐藏、`inert`、不可见或已脱离 DOM），否则回退到首个有效可聚焦控件，最后回退面板；打开自动聚焦与嵌套关闭恢复共用。
- 文档与测试：`docs/decisions/dialogs.md` 纠正“按类型固定 z 基准”与“全部入口均守卫”的夸大表述；store 单飞测试名明确 skipped 语义。
- 测试增至 251：Rust 114 + Web 121 + E2E 16；新增 CommandPalette 组件测试 5 项、Modal 首帧 z/禁用回退/父弹窗回退 3 项、store 真实顺序回归 1 项；E2E 增加 Ctrl+K 打开设置/环境/导入三条弹窗命令断言。

## [0.2.9] - 2026-12-18

弹窗栈、破坏性操作结果语义与快捷键守卫补丁：关闭 v0.2.8 复审留下的 2 个 P2 与全部 P3，不改变后端和数据库 schema。

- 焦点恢复：`Modal` 关闭时优先恢复原触发元素（即使它位于父弹窗内部），并检查元素仍已连接、可见、未禁用且不为 `body`；不可恢复时回退到剩余栈顶弹窗的 `[data-autofocus]`/首个可聚焦控件/面板，再回退 `main[data-app-main]`。
- 弹窗层级：`dialogStack` 动态计算 z-index 并通知所有弹窗订阅，栈顶永远高于其下各层；设置/环境/导入/旧历史/冲突/关闭未保存提示及更新 toast“查看”等入口在已有弹窗时不再抢占焦点，命令面板只能从无弹窗状态打开。
- 快捷键：白名单内的 Ctrl+K/S/Enter/T/W 在任一层弹窗打开时仍 `preventDefault`，但不执行应用动作；通过共享 `handleAppShortcut` 统一处理。
- 单飞与结果：`clearHistory`、`deleteCollection`/`deleteRequest`/`deleteEnvironment`、`restoreBackup`/`deleteBackup`/`resetData`、旧历史处置改为返回 `success`/`failed`/`skipped` 结果；备份恢复/删除/重置使用全局互斥键，不同名称也不会并发执行；UI 仅在成功时清空草稿/选中状态，失败保留当前内容。
- 测试增至 241：Rust 114 + Web 112 + E2E 15；新增 Modal 嵌套焦点/回退/动态 z-index、`singleFlight`、`shortcuts`、`dialogStack`、store 失败/互斥结果、`EnvironmentDialog` 失败保留草稿测试；E2E 增加弹窗内 Ctrl+T 守卫、嵌套弹窗 z-index 与焦点回到行内触发按钮断言。

## [0.2.8] - 2026-12-17

弹窗、确认与全局快捷键硬化：关闭 v0.2.7 遗留的 3 个 P2，并补齐组件与 E2E 回归。

- 确认框主操作在切换/打开后有 300 ms 冷却，忽略 `event.detail > 1` 的重复点击并按请求重建对话框；重要备份二次确认不可被双击穿透。
- 全局快捷键在任一层弹窗打开时禁用（命令面板也不可在更高层弹窗上打开），Escape/Tab 与遮罩关闭只作用于 `dialogStack` 栈顶；`Modal` 挂载时仅栈顶层自动聚焦，关闭时优先恢复同层弹窗，否则恢复触发元素或回退 `main[data-app-main]`。
- 破坏性操作增加 in-flight 去重与禁用态：清空历史、删除集合/请求/环境、恢复/删除备份、清空本地数据、旧历史处置在确认后只执行一次；store 层对 `clearHistory`/`restoreBackup` 单飞，支持队列切换取消与卸载释放。
- 新增 `Modal`/`ConfirmDialog` 组件测试（jsdom 仅用于测试）与 store 单飞/快捷键守卫测试；E2E 增加快捷键守卫、二次确认防双击、嵌套确认焦点恢复场景。
- 测试增至 224：Rust 114 + Web 95 + E2E 15；`npm run verify`、`cargo fmt --check`、clippy (`-D warnings`) 通过；无数据库 schema 变更。

## [0.2.7] - 2026-12-16

弹窗交互与可访问性统一：修复历史清空在确认前就生效的问题，统一全应用弹窗的层级、焦点、关闭与视觉规范。

- 历史记录“清空”改为等待 `ConfirmProvider` 确认后才进入清空状态并调用 `clearHistory`；取消、X、遮罩与 Escape 不再提前清空。变量保存校验失败等提示改走应用内通知，不再使用原生 `confirm`/`alert`。
- 新增统一 `Modal` 契约：`sm/md/lg/xl/2xl` 尺寸、`align`、`hideHeader`、`dismissible`、`zLevel`、`ariaLabel`、`bodyClassName`；同一时间只有栈顶弹窗可响应 Escape/遮罩关闭，Tab 焦点锁定在弹窗内，关闭后恢复触发元素焦点，打开期间锁定页面滚动。
- 新增 `ConfirmProvider`/`useConfirm`：支持 `confirm`（取消/确认，危险操作使用 danger 样式）与 `notify`；多个确认请求按队列串行处理，弹窗卸载时安全释放结果。删除环境/集合/请求、清空/降级旧版历史（不可关闭）、恢复/删除备份、清空本地数据均迁移到统一确认框；二级确认（重要备份删除）仍保留。
- 所有业务弹窗（设置、环境变量、导入、生成代码、WebSocket、集合/变量弹窗、旧历史处置）统一样式、最大高度、页脚与关闭按钮；命令面板改为顶层 `Modal`（`zLevel="palette"`）以复用焦点与关闭语义。导入弹窗页脚统一移入 `Modal` footer 插槽。
- 测试增至 212：Rust 114 + Web 84 + E2E 14；新增 `dialogStack` 单测，E2E 增加“取消历史清空不生效、确认后才清空”“嵌套确认仅关闭顶层并恢复焦点”场景。

## [0.2.6] - 2026-12-16

安全、恢复与变量一致性硬化：关闭 v0.2.5 审计的 P1/P2 门禁，为 Runner 前冻结可靠性与隐私契约。

- secret 变量解析统一按 `runtime > environment > collection > globals` 选择生效值、生效 secret 标记与值级擦除列表；修正跨作用域同名 secret/非 secret 错配，safe URL、headers、body、GraphQL/form 与测试脚本共用同一 taint 来源；header key 引用 secret 时一并脱敏。
- 加密变量校验拒绝空白值、少于 4 个字符或 Unicode 码点不足 4 的值；值级脱敏覆盖原值、统一 percent-encoding、标准 base64、base64url 与 JSON 转义，前端与 Rust 使用相同固定向量。脚本 `__isSecret` 改为精确匹配，避免 `test`/`1` 之类的子串误 taint。
- `variables_apply` 返回 `{ applied, revision }`；前端按作用域串行应用脚本 delta，成功时单调更新环境/集合/全局 revision，资源被删除或写失败时重新加载并提示。环境、集合、全局变量编辑器引入 base/draft/remote 合并：仅远端变化自动合入，仅本地变化保留，同一 key 双方修改才显示冲突并要求显式选择；打开弹窗期间外部更新不再清空未保存草稿，修复脚本写入后首次保存必然 CONFLICT 的工作流。
- metadata 历史不再保存 URL（协议/主机/路径/查询/片段）、请求名、请求头、请求体、响应、断言与脚本，仅保留方法/状态/耗时/大小/时间/记录 ID；redacted 档 `redact_url` 始终移除 fragment，并修复 query/fragment 敏感参数与迁移历史路径残留。`legacy_history_pending` 期间后端拒绝新历史写入，Done 返回 `historyError` 并提示，避免清空/降级时误伤待处置期间的新记录。
- 备份恢复链路先对当前数据库执行 `VACUUM INTO pre-restore-<时间戳>.db` 一致性快照并校验可读，再写 restore marker；快照或 marker 失败不覆盖当前库。备份列表统一标记 `unreadable`、`isRestoreSafety`、`requiresConfirmation`，后端强制确认 `pre-v3-*`、`pre-v4-sensitive-*`、损坏备份与含旧历史的库；`pre-restore-*` 不参与普通轮转，可显式删除。设置文案明确只有应用内更新会在备份失败时中止安装，手动安装包升级需先手动备份。
- 脚本 prelude 封闭内部状态、冻结 `pm`/`console`/`chai` 命名空间并捕获内建函数，脚本无法改写 `__secretRead`/`__collect` 或绕过 taint；读取 secret 后脚本写入变量保守标记为 secret。HTTP 请求在预请求/测试脚本、响应流、历史写入前检查取消，以历史提交为单终界：提交前取消清理临时文件、不写历史且只发一次 `Error{cancelled}`，提交后不再发取消终态。
- WebSocket 连接表加入单调 generation，`begin` 替换同 id 连接后旧任务清理只作用于自己的 `(id, generation)`，不会删除新连接；前端仍按 sessionId 过滤旧事件。
- 测试增至 208：Rust 114 + Web 82 + E2E 12（扩展变量弹窗保存/无冲突、metadata 隐私与备份创建场景）。

## [0.2.5] - 2026-12-15

历史秘密脱敏与资源边界补丁：secret 来源感知、v3 历史显式处置、WebSocket 出站预算与取消/一致性补强。

- secret 变量解析改为带来源/taint 的元数据；请求仍发送解析后的真实值，历史改用独立安全快照，按实际 secret 值脱敏 URL、任意 header 与结构化 body，metadata 档位不再保存自由文本。
- `redact_url` 补齐 URL userinfo、fragment 与查询参数保留；query-auth 兼容已有 query/fragment 与 Azure SAS `sig`；敏感键匹配补充 `passwordHash` 等厂商别名。
- 数据库升级到 `user_version=4`：已有 v3 历史先标记 pending、不自动复制敏感备份，也不在未确认时清理；首启弹窗提供“清空历史 / 降级为元数据”或显式创建 `pre-v4-sensitive-*.db` 敏感备份。
- 备份列表标记迁移/敏感/含旧历史备份；敏感备份恢复需显式确认；普通自动轮转只处理 `apilite-*`。
- 变量名在环境/集合/全局保存与前端编辑器中校验：enabled 变量名非空且唯一，disabled 重复允许；环境、集合、全局变量保存加入修订号冲突检测。
- WebSocket 出站增加每连接累计 8 MiB 字节预算与 4 MiB 单条上限；连接中可直接“断开”取消握手；HTTP 响应头等待与 WS 握手取消均返回唯一终态。
- HTTP/WS 事件字段统一按 camelCase 序列化，修复 Done 中 `envVars`、`environmentId`、`historyId` 等字段前端读不到的问题。
- 测试增至 138：Rust 86 + Web 42 + E2E 10。

## [0.2.4] - 2026-12-11

可靠性与隐私硬化：变量并发写回、脱敏补漏、WebSocket 资源边界。

- 变量持久化改为后端 `variables_apply` 原子 delta 合并：同一数据库锁/事务内完成读、解密、合并、加密、写回，并发的多个请求不再用旧快照互相覆盖新增键。
- Done 按“删除优先、再设置”的顺序应用 runtime/环境/集合/全局；环境或集合已被删除时给出明确警告并降级，不改写其他目标。
- 历史脱敏改为精确键 + 后缀匹配，补齐 `apiToken`、`auth_token`、`clientSecret`、`X-Amz-Security-Token` 等变体；测试名称统一为 `测试 N`，不再保存动态名称。
- 迁移前备份删除改为逐条 + 二次确认，避免误删唯一回滚点；普通备份自动轮转策略不变。
- WebSocket 库层限制 4 MiB 帧/消息，入站预算 1000 条 / 8 MiB 超限后以 `1009` 关闭并提示重连；删除“暂停/恢复”语义。
- 前端消息预算按 UTF-8 实际字节计算，二进制取 `max(size, base64长度)`；其余输入按实际字节数计。
- 历史/集合搜索转义 `%`、`_`、`\`，用户输入按字面量匹配。
- 测试增至 97：Rust 62 + Web 30 + E2E 5。

## [0.2.3] - 2026-12-10

变量、隐私与 WebSocket 入站硬化：脚本变量改为增量合并，历史与备份策略收紧，长连接具备入站额度与批量下发。

- 脚本变量结果只回传本次变更与删除项，预请求/测试按增量合并到执行作用域，不再用脚本结果覆盖基线；`unset` 后立即 `get` 返回 undefined。
- 请求携带发送时的 `environmentId`，响应按该环境写回；期间切换环境或删除环境不会写错目标，缺失时降级到运行时变量并提示。
- 测试脚本抛错时不应用该脚本的变量副作用，保留预请求阶段的变更；变量刷新后 PATCH 使用最新快照。
- 历史脱敏补齐 URL userinfo、代理凭据、`x-access-token`/`x-client-secret` 等敏感头；历史不再保存脚本源码，测试仅保留名称与结果。
- 迁移备份 `pre-v3-*.db` 永不自动轮转，设置页标记“迁移前”并支持显式删除；常规备份只轮转 `apilite-*.db`。
- WebSocket 入站限制为每连接 1000 条 / 8 MiB，超限暂停转发并提示重连；入站消息按 200 条 / 256 KiB / 50 ms 批量下发，单帧仍限 4 MiB。
- 二进制发送先解码再按字节校验，修复 base64 文本长度导致的误拒绝。
- 测试增至 83：Rust 55 + Web 28。

## [0.2.2] - 2026-12-09

Runner 前的可靠性与隐私门禁：变量回写、历史脱敏、异步数据库、错误路径和 WebSocket 背压。

- 变量契约固定：`pm.variables` 仅标签运行时；`pm.environment` 持久化到激活环境；`pm.collectionVariables` 持久化到所属集合；`pm.globals` 持久化到全局；无激活环境时降级为运行时变量并提示。
- 支持 `pm.*.unset()` 的删除语义：脚本结果新增 removed 列表，前端合并时删除优先，不再只做覆盖。
- 新增 `historyDetailLevel`（默认 `redacted`，可选 `metadata`）：URL 敏感参数、认证头、Cookie、JSON/urlencoded/formdata/raw 请求体与响应预览统一脱敏；metadata 仅保留方法、URL、状态、耗时和大小。
- 数据库升级到 `user_version=3`：旧历史原地脱敏，迁移前自动生成 `pre-v3-*.db` 备份。
- 数据库操作改为 `spawn_blocking`，避免同步 SQLite 阻塞 Tauri 异步运行时；新增 32 并发访问测试。
- 预请求脚本可以修改请求体：统一重建最终快照，GraphQL/表单/原始 body 与测试、历史记录保持一致；非法 body 格式在发送前明确报错。
- 错误路径统一：文件创建/写入/flush 失败、超限、取消都会清理临时文件并只发送一次 Error，不再出现 Error 后又 Done。
- 关闭未保存标签增加“保存并关闭”；历史写入失败会提示但不影响请求结果。
- 脚本超时改用原子中断标志；WebSocket 发送队列限制 256 条、单条消息 4 MiB，超限提示且不中断会话；UI 预览截断到 64 KiB。
- 历史/集合中缺失 `enabled` 字段的旧数据按启用处理。
- 测试从 47 提升到 65：Rust 41 + Web 24。

## [0.2.1] - 2026-12-08

更新源切换到 GitHub Release，后续版本可直接在应用内自动更新。

- `tauri.conf.json` 的 updater endpoint 改为 `https://github.com/anncfei/api-lite/releases/latest/download/latest.json`。
- `scripts/release.ps1` 默认生成指向 GitHub Release 资产的 `latest.json` 与 `SHA256SUMS`，保留 `APILITE_UPDATE_BASE_URL` 供本地更新测试。
- 发布时需把安装包、`.sig`、`latest.json`、`SHA256SUMS` 上传到对应 tag 的 Release；`latest.json` 会随最新 Release 被 Tauri 自动读取。
- 0.2.0 安装包的 endpoint 是占位地址，需手动安装一次 0.2.1，之后才能使用 GitHub Release 自动更新。

## [0.2.0] - 2026-12-08

“可信内核”版本：修复 5 个 P0 缺陷，补齐数据安全、临时文件生命周期与流式性能。

- 修复 `pm.response.text()/json()` 自引用，并补 `pm.response.reason()`、状态码/耗时/大小时长字段。
- 修复 GraphQL 请求体重复构建、variables 不解析的问题；发送单一 payload，旧数据兼容回退。
- 显式 `Content-Type` 不再被覆盖；多段表单支持自定义 boundary，避免边界不匹配。
- 统一 terminal 状态：流错误/超限/取消只发一次错误事件，不再追加 Done；前端忽略迟到事件。
- 修复 crypto 中文乱码，补中文与 emoji 加解密、损坏密文测试。
- 临时响应文件：按请求清理旧文件、文本正常结束即删、二进制/超限保留至标签关闭；启动清理 24 小时前残留；设置页支持手动清理。
- HTTP 客户端按配置池化（LRU 8），不再每请求重建；Cookie 持久化保持共享。
- SSE/流式响应改为分块解码 + 50 ms 合并刷新，移除 O(n²) 文本复制；关闭标签释放缓冲区。
- 集合 secret 递归加密存储（含文件夹变量）；旧数据迁移时加密，并先自动备份数据库。
- 数据库 `user_version=2` 顺序迁移，启动 `PRAGMA quick_check`；全新库不再生成多余的迁移备份。
- seed 改为一次性标记，删除示例数据后不会在重启时复活。
- 日志上限改为 5 个文件滚动；关闭未保存标签会二次确认，删除集合级联关闭标签。
- 编码识别支持 BOM/UTF-8/GB18030；query 变量遵循 enabled 状态；默认重定向上限统一为 10。
- 查看临时响应/恢复备份增加目录白名单校验，阻止路径穿越。
- 发布脚本强制 HTTPS 更新地址且必须与 `tauri.conf.json` 一致；禁止自动降级。
- 测试从 7 Rust + 10 Web 提升到 29 Rust + 18 Web（共 47）。

## [0.1.2] - 2026-12-07

- 全面美化下拉框：统一 Radix Select，带主题化弹层、勾选、键盘导航与滚动，替换全部原生 select。
- 界面字体整体放大：新增语义化字号 token 与“界面字体大小”设置（小/标准/大/特大），默认“大”，代码编辑器同步缩放。
- 统一按钮、标签、状态栏、表格、对话框的字号层级，修复文字过小与设置项换行问题。

## [0.1.1] - 2026-12-07

- 修复前后端命令参数契约（集合/请求/环境保存、设置、历史、备份恢复）。
- 修复发送请求参数的扁平化契约，HTTP 请求、SSE、WebSocket 全链路通过端到端验证。
- 修复 JSON/XML/HTML 请求体未发送的问题。
- 环境变量 secret 接入 Windows DPAPI 加密存储。
- `pm.globals` 读写接入；脚本设置的全局变量会同步回设置并持久化。
- 完成 NSIS 安装包与 Tauri Updater 本地更新链路；验证 0.1.0 → 0.1.1 应用内升级、备份与数据保留。

## [0.1.0] - 2026-12-07

- 首个可用版本：HTTP 请求、Query/Header/Body/Auth、变量与环境、集合与历史。
- SSE 流式响应、WebSocket 收发、QuickJS 前置/测试脚本（pm API + Chai）。
- cURL / HAR / Postman v2.1 导入，Postman 集合 / cURL 导出，多语言代码生成。
- Cookie 持久化、代理、TLS 开关、HTTP/2、取消请求、响应临时文件与 10MB 展示上限。
- Windows 用户级 NSIS 安装、Tauri Updater + minisign 签名、本地备份/恢复。
- 深色/浅色主题、命令面板、中文界面。
