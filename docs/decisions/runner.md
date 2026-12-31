# ADR-0005：Runner 执行契约、报告与退出码

- 状态：已接受并随 **v0.3.0（2026-12-31）** 发布；切片 A–I、安装包与独立 CLI 资产均已完成验收，见 §8.1
- 日期：2026-12-20
- 关联：`docs/roadmap.md` §4.2、§5；`docs/decisions/variables.md`、`docs/decisions/history.md`

## 背景

ApiLite v0.2.10 的调试发送由前端构造参数、Rust 发请求并执行 QuickJS 脚本。v0.3.0 要让同一集合在 GUI Runner 与 CLI 得到一致结果，并在断网或 CI 中给出可机器判定的报告与退出码。如果 GUI 和 CLI 各自实现变量、断言、重试、取消和退出码，结果会漂移；如果报告把响应、错误文本或脚本写入原样落盘，又会扩大凭据泄露面。

本 ADR 先固化共享内核的边界和可观察语义。v0.3.0 已交付切片 A–I：共享 Rust Runner 内核、JSON/JUnit 报告、`apilite-cli run`、Tauri 单运行后台服务、按需加载的 Runner UI、GUI 报告提交与进程内最近运行摘要。桌面安装包与独立 Windows x64 CLI 均随 GitHub Release 发布，真实安装包上的旧功能回归以及 Runner 通过/失败/取消/报告写出/回滚/历史刷新已通过；实现和最终验收证据见 §8.1 与 `docs/verification.md`。文件上传、multipart、二进制/GraphQL body、OAuth2、完整 `pm.*`、`persistScriptWrites` 持久化和跨进程历史仍未实现，不得视为已支持。

## 1. 范围与术语

- **MUST / MUST NOT**：验收和契约测试必须断言的规则。
- **RunPlan**：一次运行的规范化输入：集合、可选环境、选择范围、迭代、失败策略、重试、间隔、超时、报告捕获和持久化开关；不含秘密值。
- **WorkspaceSnapshot**：运行开始时的不可变集合/环境/全局变量快照，加上本次显式的运行时变量覆盖。
- **运行作用域（run scope）**：本次 run 的内存变量状态，从快照初始化，跨用例、跨迭代保留；默认在 run 结束时整体丢弃。
- **用例（case）**：某请求在某个迭代中的一次出现（visit）。一次出现可包含多次尝试（attempt）。
- **适配器**：GUI 的 Tauri 命令层与 CLI。适配器只做参数/文件解析、调用内核、格式化输出和映射退出码，不得另写变量、断言、重试或退出码语义。

不在 v1：并发大于 1、HTML 报告、CSV 数据驱动、远程脚本/插件、OAuth2/mTLS、跨平台。`pm.sendRequest` 继续明确拒绝，不是本次新增能力。

## 2. 共享执行内核边界

1. 核心语义由链接进 `apilite_lib` 的 Rust 内核提供，CLI 不启动 WebView、不依赖 Node，也不通过 shell 调 GUI。逻辑模块在后续实现切片落地；实现路径可变，本文语义不变。
2. 内核负责：计划校验与规范化；变量合并、模板解析、动态变量、auth/body/请求构造；脚本沙箱和断言捕获；游标/迭代/重试/bail/取消/截止时间；响应计量与脱敏；生成统一结果模型和 JSON/JUnit 字节。
3. 内核通过可注入的**传输接口**发真实请求（reqwest 适配器或确定性 mock）、可注入的时钟和取消令牌工作；脚本只在 QuickJS 沙箱运行，不能访问文件系统、网络、进程或模块加载。
4. 真实传输之外的测试 MUST 能用 mock 传输、假时钟和/或明确事件驱动完成，不访问真实网络。夹具中的 `runner.invalid` 主机只是语义占位，不会被解析或访问。
5. GUI 现有单次调试发送和 Runner 最终 MUST 复用同一变量解析、请求构造、脚本/断言、结果与脱敏规则。迁移完成前不得声称 GUI/CLI 一致；本切片不修改现有发送实现。

### 2.1 变量与请求构造

- 作用域优先级保持 `runtime > environment > collection > globals`；同名变量逐作用域覆盖，`secret` 标记与生效 owner 跟随取值来源，沿用 ADR-0001 及 v0.2.5/v0.2.6 修订。
- 模板解析保持 `{{\s*name\s*}}`、递归最多 10 层、未知占位符保留原样、空/未定义按现有规则处理；动态变量沿用现有集合。`pm.variables` 是 runtime 作用域视图，`pm.environment` / `pm.collectionVariables` / `pm.globals` 是各自作用域；`unset` 产生本次请求 delta 的 tombstone，后续 `get` 不回退到快照值。
- 脚本各作用域的写入先进入**当次尝试的 delta**；只有最终尝试正常完成（`passed` 或 `failed`，即 HTTP 完成且测试脚本正常返回）才把 delta 合并进运行作用域。`error`、取消、超时、被重试取代的中间尝试都不提交任何脚本写入或控制流。
- 脚本顶层抛错/超时/取消时，该次脚本调用的变量写入、断言之外的控制效果（`setNextRequest`）全部丢弃；抛出前已经由 `pm.test` 记录的结果仍保留为事实，但用例不会因此变成通过。
- 预请求脚本成功后的变更只对该次尝试可见（同尝试的测试脚本可见）；尝试间互相隔离。重试从该用例开始前的运行作用域重新克隆，不继承被丢弃尝试的变量、Cookie 变更之外的控制状态或跳转。
- 请求模板在请求发送时解析；预请求脚本对 `pm.request` 的修改并入本次尝试请求，不反向修改快照。变量/请求构造的 golden 结果以实际交给传输层的请求为准。
- 切片 C 的当前构造边界：`RunnerRequest.body` 支持 `none` / `raw` / `json` / `xml` / `html` / `urlencoded`；`json`/`xml`/`html` 缺省 Content-Type 分别为 `application/json` / `application/xml` / `text/html`，`raw` 使用显式 `contentType`，`urlencoded` 缺省 `application/x-www-form-urlencoded` 且只编码启用字段。`auth` 支持 `none` / `basic` / `bearer` / `apikey`（header 或 query）；`basic` 生成 `Authorization: Basic`，`bearer` 生成 `Authorization: Bearer`，`apikey` 的 query 值按 form-urlencoded 规则编码。Cookie 按声明顺序合并为单一 `Cookie` 请求头，非法名/值在执行前拒绝。前端已有的 `$guid`、`$randomUUID`、`$timestamp`、`$isoTimestamp`、`$randomInt`、`$randomAlphaNumeric`、`$randomBoolean`、`$randomEmail`、`$randomFirstName`、`$randomLastName`、`$randomCity`、`$randomCountry`、`$randomPhoneNumber` 按同名集合提供形状一致的值，显式作用域值仍优先，未知占位符保留；这些生成的动态值不写回快照。文件/表单多部分/二进制/GraphQL body 与 OAuth2 等未实现认证均在创建传输前显式拒绝。派生凭据进入本次构造的脱敏集，`observedRequests` 与捕获预览仅暴露脱敏结果，不修改实际发送的请求；secret 值仍以现有 v0.2.6 的脱敏阈值与变体规则为准（极短值不保证作为自由文本子串被替换）。
- Runner/CLI 默认**不改**数据库中的环境、集合或全局变量，也不写现有交互式 `history` 表。`persistScriptWrites` 默认 `false`；只有适配器显式开启后才按第 7 节持久化环境/集合/全局的成功 delta，`pm.variables` 永不持久化。

## 3. 计划规范化、顺序与硬上限

### 3.1 RunPlan

| 字段 | 默认 | 规则 |
| --- | --- | --- |
| `collectionId` | 必填 | 必须存在于 WorkspaceSnapshot；否则配置错误 |
| `environmentId` | `null` | 存在则取运行开始时快照；不存在/为 null 时不启用环境 |
| `selection` | `{mode:"all",requestIds:[]}` | `mode` 只允许 `all` / `ids`。`ids` 去重后按集合顺序过滤；未知 ID、空选择都拒绝 |
| `iterations` | `1` | 整数 `1..10000` |
| `failurePolicy` | `continue` | `continue` / `bail`；`bail` 在用例最终 `failed` 或 `error` 后停止调度后续用例 |
| `maxAttempts` | `1` | 整数 `1..5`；对每个已开始用例最多尝试次数（含首次） |
| `delayMs` | `0` | 整数 `0..60000`；仅相邻两个已执行用例之间等待，首次前、末次后、重试之间不等待 |
| `concurrency` | `1` | v1 只接受 1；其他值拒绝（为将来保留字段，不做静默串行化） |
| `runTimeoutMs` | `1800000` | 整数 `1..1800000`，本次运行执行阶段的总墙钟预算（含重试和 delay，不含报告序列化/写入） |
| `capture` | `none` | `none` / `failures` / `all`；仅控制响应正文预览，不改变请求、断言或 hash |
| `previewBytes` | `2048` | 整数 `0..4096`；捕获预览的 UTF-8 字节上限 |
| `persistScriptWrites` | `false` | 布尔；显式允许才持久化脚本对 environment/collectionVariables/globals 的写入 |
| `runtimeVariables` | `{}` | 仅本地/显式输入，作为本次运行的初始 runtime 覆盖；值可为 secret，**不得进入报告** |

配置错误 MUST 在执行任何用例前以退出码 2 拒绝，不产生已提交报告。未知字段、重复请求 ID、损坏的文档/快照、无效选择/数值、`concurrency != 1` 都归此类。稳定的配置拒绝 `errorCode`：字段/数值、未知 ID、类型等一般校验为 `INVALID_PLAN`；选择解析后没有可执行用例为 `NO_CASES`；静态计划用例数 `resolvedRequests.length × iterations > 10000` 为 `PLAN_TOO_LARGE`；`concurrency != 1` 为 `UNSUPPORTED_CONCURRENCY`；快照自身损坏/重复 ID 为 `INVALID_WORKSPACE`。校验先于任何请求/脚本/报告；拒绝时适配器只在内存结果或 stderr 暴露 `errorCode`，不写入报告文件。

### 3.2 顺序

- 迭代是外层循环 `iteration = 0..iterations-1`；每轮内按解析后的请求顺序执行。请求顺序与集合在 GUI 中的持久化顺序一致，选择只做筛选，不重排。文件夹按持久化遍历顺序展开（实现以同一 resolver 供 GUI/CLI 使用）。
- 正常流转：当前请求结束后游标 `+1`；到达表尾则进入下一迭代并从第一个请求开始；最后一轮表尾正常结束，`termination.reason="completed"`。
- 默认 `failurePolicy=continue` 不因断言失败、连接失败或脚本错误中止后续用例；`bail` 只由最终用例结果 `failed`/`error` 触发，重试尚未耗尽不触发。

### 3.3 硬上限（不可通过配置放宽）

| 项 | 上限/行为 |
| --- | --- |
| 已执行用例 | `MAX_EXECUTED_CASES=10000`；由于跳转/循环将开始第 10001 个时不再执行，`termination.reason="case_limit"`，`status="failed"`，退出码 1；剩余计划项 `skipped`（reason `case_limit`） |
| 每用例尝试 | 最多 5；总尝试数受用例数和墙钟截止约束 |
| 运行墙钟 | `runTimeoutMs` 不超过 30 分钟；到截止时间则中断在途尝试/等待。在途用例 `error`、`error.code="run_time_limit"`；其余 `skipped` reason `run_time_limit`；`termination.reason="time_limit"`，`status="failed"`，退出码 1（不是用户取消 3） |
| 脚本 | 沿用 QuickJS：每次脚本调用 1500 ms、64 MiB 内存、1 MiB 栈；日志最多 200 条；无文件/网络/进程/require。Runner 不把脚本日志写入报告 |
| 断言 | 每用例最多记录 1000 个 `pm.test` 结果；超出即该尝试 `error`、`error.code="assertion_limit_exceeded"`，不得以通过收尾 |
| HTTP 响应 | 沿用 v0.2.10：完整响应硬上限 300 MiB，超限/读失败是 `error`；脚本可见预览沿用 10 MiB 显示上限。响应完成前失败不算 HTTP 结果 |
| 报告 | `MAX_REPORT_BYTES=16 MiB`；完整序列化超过上限则报告写入失败、退出码 4，不产出截断的半份 JSON/JUnit |
| 诊断文本 | 单条名称/错误/警告脱敏后按 UTF-8 边界截到 1024 字节；响应预览按 `previewBytes` 截断 |
| Runner 历史 | 不写交互式 history；GUI 若显示最近运行，只保留最近 50 条非敏感摘要（runId/时间/状态/计数/退出码），不保留响应预览或错误正文；CLI 不写运行历史 |

复用动态变量/随机值的用例不能把随机输出本身当 golden；夹具只固定确定性语义。

## 4. 单用例执行、重试与解除歧义

### 4.1 尝试阶段

1. 以规范化 case ID 物化用例；只有实际开始的尝试才消耗尝试次数和耗时。
2. 如果开启脚本（`scripts.enabled && phase.trim() != ""`），先运行预请求脚本。`pm.test` 在脚本内同步捕获异常并继续脚本；断言失败不阻止请求发送。预请求脚本顶层异常/超时/取消使尝试 `error`，不发送 HTTP。
3. 用尝试作用域构造请求并经传输发送。HTTP 4xx/5xx 本身**不**使用例失败；只有传输异常/超时/响应上限、脚本错误或断言失败决定结果。
4. 响应完整接收后运行测试脚本（若启用）；脚本内可使用预请求成功后的变量和请求状态。顶层异常/超时/取消使尝试 `error`，即使之前已有断言通过；该测试脚本的 delta 与跳转丢弃。
5. HTTP 完成且测试脚本正常返回时：任一已记录断言 `failed` → 用例 `failed`（reason `assertion_failed`，error=null）；否则 `passed`。未启用脚本或没有断言而 HTTP 完成 → `passed`。
6. 状态优先级 `cancelled > error > failed > passed`。取消中的用例不写成功历史/报告成功结果；已记录断言可保留但状态为 `cancelled`。

### 4.2 重试

- 最终尝试前，若尝试结果为 `failed` 或 `error`（非取消、非截止终止）且已用尝试数 `< maxAttempts`，立即重试；无隐式退避。取消不重试。
- 每次尝试重新从用例前的运行作用域开始；中间尝试的断言/错误不进入报告的 `assertions`/`error`，只体现为 `attempts` 与 `retries=attempts-1`（跳过用例两者为 0）。最终尝试的断言才汇总进 `summary.assertions`。
- 只有最终尝试为正常完成的 `passed`/`failed` 才提交其变量 delta 与有效跳转；`error`/`cancelled` 不提交。最终 `failed` 也提交（测试脚本是正常返回的）；若测试脚本抛错则为 `error`，不提交任何尝试写入。
- `bail` 只在最终尝试结束后判定；中间失败但重试成功不触发 bail。`delayMs` 不插在重试之间。

### 4.3 稳定 ID

- `%enc(x)`：UTF-8 字节做 RFC 3986 百分号编码，仅保留 `A-Z a-z 0-9 - . _ ~`，其余字节写作 `%XX`（大写十六进制）。
- **用例 ID**：`c:%enc(collectionId):r:%enc(requestId):i:<iteration>:k:<occurrence>`。`iteration`、`occurrence` 均从 0 开始；`occurrence` 是同一 `(requestId, iteration)` 已物化条目（含 skipped）的序号。普通每迭代一次的用例恒为 `k:0`；循环回到同请求时自增，绝不使用可变显示名或 URL 生成身份。
- **断言 ID**：`<phase>:a:<index>`，`phase` 为 `pre` 或 `test`，`index` 是该次脚本调用内 `pm.test` 的 0 基调用序号。重名断言仍是不同 ID；断言显示名可被脱敏/截断，绝不参与身份。脚本抛错不是合成断言，不占 `a:<index>`。
- 请求 ID 必须在集合内持久且唯一；外部文件导入若缺 ID，由加载器在快照内确定并保持不变，不能在每次运行时重新随机。显示名可变，仅用于脚本按名称查找的回退。

### 4.4 `setNextRequest`

- v1 提供 `pm.execution.setNextRequest(value)`；同时提供旧入口 `postman.setNextRequest(value)` 作为同语义别名，整个 0.3.x 兼容，每次运行首次使用产生去重 warning `legacy_postman_api`。不借此声称支持其他旧 `postman.*` API。旧别名最早也只能在 0.4.0 后移除，且须另行记录迁移。
- 可在预请求或测试脚本调用；只对最终正常完成的尝试生效。同一尝试内多次调用**最后一次成功调用覆盖之前的值**；预请求设置后测试脚本未设置则保留。`error`/超时/取消丢弃本尝试全部调用，包括预请求里的调用。
- `value` 必须为非空字符串或 `null`；其他类型立即抛脚本错误（成为 `script_error`）。字符串先在本次运行解析出的请求集合中按**持久 requestId 精确匹配**；没有 ID 命中才按请求显示名精确匹配。ID 命中优先于另一个请求恰巧同名。
- 名称无匹配 → 尝试 `error`、`error.code="next_request_not_found"`；名称命中多个 → `error.code="next_request_ambiguous"`，不得取第一个。两者均不提交跳转、不提交脚本写入，沿用失败策略（默认游标仍是当前+1）。
- 命中某请求：下一次执行同一迭代内该请求（允许向前/向后，因而可循环）；不推进迭代。游标自然走完表尾且无跳转才进入下一迭代。向后循环回到已执行请求会生成新 `k` 的用例 ID。
- `null`：当前用例正常完成后**有意提前结束整个 run**（跨全部剩余迭代），`termination.reason="next_request_stop"`；若已执行用例无 failed/error 则 `status="passed"`、退出码 0。剩余未执行位置不物化为 skipped，也不执行脚本/HTTP。若当前用例断言失败且策略 `continue`，仍提前停止但 `status="failed"`、退出码 1；`bail` 在停止前仍优先触发，此时 pending 项按 `bail` 计 skipped。
- 循环由 `MAX_EXECUTED_CASES` 与墙钟硬约束；`null` 是正常退出循环的推荐方式，不是资源上限。

### 4.5 终止时的 skipped

用例物化顺序即报告 `cases` 顺序：已执行用例按发生顺序；因 `bail`、外部取消、`time_limit`、`case_limit`、显式持久化失败在终止点剩余的计划位置随后按迭代/请求顺序补为 `skipped`。对当前迭代从当前游标之后的默认位置起到表尾，再对以后每个迭代从第 0 个请求起，各物化一条；跳转略过的位置不补录，已执行的额外循环访问不重复补录。`skipped` 的 `reason` 分别为 `bail` / `run_cancelled` / `run_time_limit` / `case_limit` / `persistence_failed`，`attempts=0`、`retries=0`、`assertions=[]`、`response=null`。`next_request_stop` 不补 skipped。`k` 沿用同 `(requestId, iteration)` 已物化条目数。

## 5. 单一终态、取消与退出码

### 5.1 状态机

`validating → running → sealing → terminal`。配置失败在 `validating` 直接拒绝（无 report、退出码 2）。进入 `sealing` 后结果快照封存；取消/截止只在 `running` 的取消点生效：脚本 interrupt、传输等待/流读取、重试间隙或 `delayMs` 等待。`validating` 不运行脚本、不开网。

每个运行 MUST 恰好进入一个终态：`passed` / `failed` / `cancelled` / `error`。终态由原子一次判定；迟到事件、重复取消、取消后的传输回调/脚本结果全部忽略。用例每次尝试也只有一个内部结果，只有最终尝试形成用例结果。取消后不写成功、不追加 Done/历史、不留下半成品临时响应文件；在途用例 `cancelled`，未开始位置按 4.5 补 `skipped` reason `run_cancelled`。取消发生在 `delayMs`/重试间隙（没有在途尝试）时直接终止并补 skipped；已经 `sealing` 后的取消信号忽略，不改变退出码或报告。

报告序列化和写入在 `sealing` 后执行。单目标报告必须先写同目录临时文件，完整成功后再原子重命名；任何序列化/写入/重命名失败清理临时文件、不覆盖或留下半成品最终文件。多目标时任一目标失败即把结果覆盖为 `error/退出码 4`，已成功提交的其他目标仍是其完整有效文件，失败目标不得声称已写。

### 5.2 退出码（优先顺序从高到低）

| 码 | 含义 | 条件与行为 |
| --- | --- | --- |
| 4 | 内部/IO 失败 | 报告序列化/写入/重命名失败、显式持久化写入失败、内核不变量/未预期内部错误。覆盖其他结果；`status="error"`。报告目标写入失败时不产出可被当作成功的报告；CLI 必须在 stderr 给出脱敏错误并以 4 退出，绝不返回 0 |
| 3 | 被取消/中断 | `running` 中接受取消信号并完成清理；覆盖此前用例失败或通过；`status="cancelled"`。CLI 仍使用 3，不另用 130 |
| 2 | 用法/加载/配置错误 | 参数错误、文件不存在/解析失败、非法 WorkspaceSnapshot/RunPlan、空选择/`NO_CASES`、超静态上限、`UNSUPPORTED_CONCURRENCY` 等；未执行用例、未提交报告 |
| 1 | 运行失败 | 任一用例最终 `failed` 或 `error`，或 `termination.reason` 是 `bail`/`case_limit`/`time_limit`（及显式持久化失败未升级时不存在）；`status="failed"`。报告在无 IO 失败时已完整写出 |
| 0 | 通过 | `completed` 或 `next_request_stop`，且所有已物化用例都是 `passed` 或意向性停止未列出的剩余；没有 failed/error/cancelled 用例；`status="passed"` |

注意：连接失败/脚本超时等是**用例 `error`**，退出码 1，不是内部错误 4；零用例是配置错误 2，不是空跑绿的 0。报告写出成功但结果为 failed/cancelled 时，报告内 `exitCode` 分别为 1/3。explicit `persistScriptWrites` 目标缺失或写入错误为 `error`、退出码 4、`termination.reason="persistence_failed"`，在途用例保留正常结果，剩余位置按 4.5 补 skipped，并停止调度。

### 5.3 顶层结果判定

- 若封存前接受取消 → `cancelled`（3）。
- 否则若发生显式持久化失败/内部不变量错误/报告 IO 失败 → `error`（4）。
- 否则若存在最终 `failed`/`error` 用例、bail 或资源上限终止 → `failed`（1）。
- 否则 `passed`（0）。

## 6. 报告契约

### 6.1 通用规则

- JSON `schemaVersion` 固定为字符串 `apilite.runner.report/v1`；UTF-8、无 BOM、字段名 camelCase。所有必填字段必须出现（包括 null/空数组/默认值），对象按本节顺序序列化便于 diff；数组保持语义顺序。时间戳 UTC RFC 3339 毫秒（`...Z`），耗时/字节为非负整数毫秒/字节。`runId` 为不透明 UUID 字符串，仅标识本次运行。
- v1 内只允许新增可选字段且旧消费者可忽略；不得删除/改义/改类型既有字段。破坏性变更必须新版本标识（`.../v2`）并保留迁移期。消费者遇到未知 `status`/`exitCode` 不得当成功。JUnit 为下列固定映射，不新增自定义 schema。
- **JSON 必填结构**：

```json
{
  "schemaVersion": "apilite.runner.report/v1",
  "runId": "uuid",
  "startedAt": "2026-12-20T01:00:00.000Z",
  "finishedAt": "2026-12-20T01:00:00.042Z",
  "durationMs": 42,
  "status": "passed",
  "exitCode": 0,
  "plan": {
    "collectionId": "col", "environmentId": null, "iterations": 1,
    "selection": {"mode": "all", "requestIds": []},
    "failurePolicy": "continue", "maxAttempts": 1, "delayMs": 0,
    "concurrency": 1, "runTimeoutMs": 1800000, "capture": "none",
    "previewBytes": 2048, "persistScriptWrites": false
  },
  "termination": {"reason": "completed", "message": null},
  "summary": {
    "total": 1, "passed": 1, "failed": 0, "error": 0, "skipped": 0, "cancelled": 0,
    "attempts": 1, "retries": 0,
    "assertions": {"total": 1, "passed": 1, "failed": 0}
  },
  "cases": [{
    "caseId": "c:col:r:req:i:0:k:0",
    "collectionId": "col", "requestId": "req", "iteration": 0, "occurrence": 0,
    "status": "passed", "reason": null, "attempts": 1, "retries": 0, "durationMs": 42,
    "assertions": [{"id": "test:a:0", "name": "ok", "status": "passed", "error": null}],
    "response": {"status": 200, "bytes": 12, "sha256": "hex"},
    "responsePreview": null, "previewOmittedReason": "capture_policy",
    "error": null
  }],
  "warnings": []
}
```

- `termination.reason`：`completed` / `next_request_stop` / `bail` / `cancelled` / `case_limit` / `time_limit` / `persistence_failed` / `internal_error` / `report_write_failed`。`message` 为 null 或脱敏后 ≤1024 UTF-8 字节文本。
- `summary.total = passed+failed+error+skipped+cancelled`（已物化条目数）；`attempts` 是所有用例实际尝试总数；`retries = Σ max(attempts-1,0)`；`assertions` 只汇总每个已执行用例最终尝试的断言结果。`durationMs` 是运行墙钟执行耗时；在确定性测试中可注入时钟。
- 每个 case：`status` 为 `passed|failed|error|skipped|cancelled`。`reason`：passed=null；failed=`assertion_failed`；error=`error.code`；cancelled=`cancelled`；skipped 为 `bail|run_cancelled|run_time_limit|case_limit|persistence_failed`。`durationMs` 为该用例所有实际尝试耗时之和，不含用例间 delay；skipped 为 0。`retries=max(attempts-1,0)`。
- `assertions[]` 仅最终尝试：`id` 为 4.3 规则；`name` 为脱敏/截断后的显示名；`status` 只有 `passed|failed`；`error` 通过为 null、失败为脱敏截断文本。预请求的 `pm.test` 也计入 `pre:a:*`，其失败不阻断 HTTP；脚本顶层异常不生成伪断言。
- `response` 仅在 HTTP 响应体完整读完时为 `{status: HTTP 状态码, bytes: 解码后完整正文字节数, sha256: 完整正文原始字节的小写 SHA-256 hex}`，否则 null。hash/bytes 不因预览省略、捕获策略或截断而改变。
- `responsePreview`：仅当 `capture` 对该用例生效（`all`，或 `failures` 且最终 `failed|error`）、预览上限 >0、响应为合法 UTF-8 文本文本且未被 secret taint 时存在：`{text, bytes, truncated}`。先做 7.1 脱敏，再按 UTF-8 边界截到 ≤`previewBytes` 字节；`bytes` 是存储后 `text` 的 UTF-8 字节数；`truncated=true` 当且仅当脱敏后的文本因 `previewBytes` 被截短（脱敏替换本身不算截断）。默认 `capture=none` 时预览恒 null。`previewOmittedReason` 在预览存在时为 null；否则为 `capture_policy`（未请求/策略不适用/上限为 0）、`secret_taint`（若否则会捕获，但脚本读过 secret）或 `non_text`（二进制/非 UTF-8 文本）。请求头/请求体/完整响应永不进入报告。
- `error`：仅 `status="error"` 时非 null：`{code, phase, message}`；`phase` 为 `pre_request|request|tests|control|report|persistence`。稳定 `code` 至少包括：`connection_failed`、`request_timeout`、`response_read_failed`、`response_too_large`、`invalid_request`、`script_error`、`script_timeout`、`next_request_not_found`、`next_request_ambiguous`、`assertion_limit_exceeded`、`run_time_limit`、`report_write_failed`、`persistence_failed`、`internal_error`。`message` 脱敏截断。失败断言不是 error；skipped/cancelled/passed 的 error 为 null。
- `warnings`：`{code, message}` 数组，按首次出现顺序去重；`legacy_postman_api` 每次运行最多一条。文本同样脱敏截断。

### 6.2 JUnit 映射

标准 JUnit XML 仅承载用例，退出码含义通过 testsuite properties 保留：

```xml
<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="ApiLite Runner" tests="T" failures="F" errors="E" skipped="S" time="D.TTT">
  <testsuite name="apilite.runner" tests="T" failures="F" errors="E" skipped="S" time="D.TTT" timestamp="...">
    <properties>
      <property name="apilite.status" value="failed"/>
      <property name="apilite.exitCode" value="1"/>
    </properties>
    <testcase classname="apilite.col" name="req#0.0" time="0.042">
      <failure type="AssertionFailure" message="...">...</failure>
    </testcase>
  </testsuite>
</testsuites>
```

- 每个已物化 case 恰好一个 `<testcase>`，按报告顺序；`classname="apilite."+collectionId`，`name="<requestId>#<iteration>.<occurrence>"`，不包含可变显示名；`time` 为 `durationMs/1000` 固定三位小数、点号小数点。
- `T=total`；`F=failed`；`E=error`；`S=skipped+cancelled`；testsuite/root 的 `time` 为顶层 `durationMs/1000` 三位小数，`timestamp` 为 `startedAt`。
- `passed` 空 testcase；`failed` 子元素 `<failure type="AssertionFailure" message="...">`，列出该用例失败断言 ID/脱敏截断文本（预算内）；`error` 子元素 `<error type="<error.code>" message="<脱敏 message>"/>`；`skipped` 与 `cancelled` 子元素 `<skipped message="<reason 或 cancelled>"/>`。所有属性/文本按 XML 1.0 转义并剔除非法控制字符，脱敏与长度上限同 JSON。绝不含响应预览、请求头、脚本源码或原始错误堆栈。
- `properties` 两个属性始终写出，使 JUnit 消费者或人类能区分取消（3）与普通 skipped。

### 6.3 HTML 报告（v0.3.1）

- HTML 是同一 `RunReport` 的只读派生视图，不新增运行态字段或持久化模型。`RunReport::to_html_bytes` 输出 `<!doctype html>` 自包含文档，只含内联 CSS，不含脚本、事件处理器、外链、图片/框架或网络请求；CSP 为 `default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'`，并设置 `referrer` 为 `no-referrer`。响应式版式仅用于本地打开与打印。
- 所有动态文本经 HTML 转义（`& < > " '`）并移除除 tab/LF/CR 外的 C0/C1 控制字符；状态对应的 CSS class 只来自固定闭集。页面只复用 JSON 报告中已按 §7 脱敏/截断的 case、assertion、warning、termination、响应摘要（状态/字节/SHA-256）与汇总，不新增响应预览、请求头/请求体、脚本源码、原始错误或堆栈。整体仍受 `MAX_REPORT_BYTES` = 16 MiB 上限约束，超限按既有报告失败路径退出 4。
- `RunnerReportOptions` / CLI `--html` / 桌面 `reports.htmlPath` 可选加入第三个目标；空路径、无文件名、三种格式之间的 Windows 词法等价路径（大小写、分隔符、`.`/`..`、盘符边界）均在创建运行或传输前拒绝。写入、回滚和提交继续复用 `write_report_files`：全部渲染成功后暂存，按序切换，任一失败则恢复所有已存在目标并清理临时文件，随后才把终态暴露给调用方。没有报告目标时 `reportCommitted=true` 的无写盘提交边界不变；不改变 JSON/JUnit schema、报告写失败退出码或 `persistScriptWrites` 拒绝语义。
- 该格式是面向人工阅读的本地摘要，不是新的可回放格式；CLI 只接受原有 `WorkspaceSnapshot`，文档/测试不得把它描述为导入器、HTML 交互式运行器或不漏报任意业务秘密的通用净化器。已有 JSON/JUnit 文件目标兼容；新增 HTML 后的多目标原子性以测试与真实安装验收为准。

### 6.4 CLI 人类输出与 `--summary-only`

- stdout 永远不是完整报告且永不输出响应正文、秘密、请求头或脚本源码。默认（`--summary-only` 关闭）每物化用例一行简短脱敏状态（ID/状态/耗时/机器 reason），最后汇总；`--summary-only` 只输出汇总与退出码含义，不输出逐用例行。该开关不改变 JSON/JUnit 文件内容。
- 默认每行 ≤512 字节、stdout 进度部分总量上限 4 MiB；超过后不再追加 case 行并加一条截断提示，但汇总与报告仍完整产生。stderr 只输出脱敏、截断的诊断；报告 IO 失败必须在此显式说明并非零退出。
- CLI 不从 shell 环境变量读取 API 变量、token、cookie、代理或其他凭据；除显式传入的变量/环境/覆盖 flag 外，进程环境和系统凭据不可见。默认不自动使用环境代理；任何继承必须显式 opt-in。加载/导入/校验/未来的 dry-run 只解析，不执行脚本、不联网。

## 7. 脱敏、数据与安全

### 7.1 统一脱敏

- 所有字符串进入报告/进度/错误输出前，复用同一套中心脱敏规则（现有 `privacy.rs` / `redact.rs` 的 secret 变体与历史脱敏语义）：已知 secret 值的字面量、与 `encodeURIComponent` 对齐的百分号编码、标准 Base64（带 padding）、无 padding Base64url、JSON 转义表示均替换为 `[REDACTED]`。变体按长度降序替换，已知 secret 值来自生效的 secret 变量、认证派生凭据等全部生效来源；空值或长度 <4 的新 secret 不进入值擦除集合但仍受引用级 taint 保护。
- 对断言名称/错误、`error.message`、warnings、预览文本先脱敏**后**按字节截断，禁止先截断导致只泄露 secret 前缀；截断不拆 UTF-8 码点。401/500 的响应正文若在显式 capture 下展示，同样先擦除已知变体。
- 若任一次脚本读到 secret（`secret_read/secretRead` taint），该最终尝试的 `responsePreview` 必须省略（reason `secret_taint`），且该尝试产生的自由文本断言名称/断言错误/用例错误消息/该用例触发的 warnings 统一替换为固定 `[REDACTED: secret read]`（稳定 ID、状态、机器码、字节/hash 保留）。这防止脚本对 secret 做切片/拼接等非完整变体变换后经错误文本外泄。未读 secret 的用例只做 7.1 变体擦除。
- 报告 schema 没有请求快照、请求/响应头、Cookie/Set-Cookie、脚本文本、临时文件路径、日志或堆栈字段；不得以后加调试字段之名放回。`response.sha256`/`bytes` 是完整性元数据，不是正文。
- 夹具只使用明显合成的 sentinel，不含真实凭据。契约测试必须扫描整个序列化 JSON/JUnit/stdout/stderr，断言原始值及 7.1 编码变体都不出现，同时检查 `[REDACTED]` 行为。

### 7.2 可选持久化（`persistScriptWrites=true`）

- 仅适配器显式 flag/确认开关可开启；默认与 CLI 无 flag 时从不写 DB。开启后，最终尝试为正常 `passed`/`failed` 时，把成功的 environment/collectionVariables/globals delta 按现有原子 delta/修订号/tombstone/secret 标记规则写入捕获的目标；`pm.variables` 永不写。
- 目标在运行中被删除或持久化写失败：不回落写入别的环境，不吞掉；`termination.reason="persistence_failed"`、`status="error"`、退出码 4，剩余计划项 `skipped` reason `persistence_failed`。默认关闭时不产生任何 DB 写入。

## 8. 夹具、验收与后续切片

- `tests/fixtures/runner/` 是本契约的可执行数据规范：`README.md` 给出夹具 schema 与字段断言规则；`manifest.json` 列需求覆盖与目标切片；各 `*.json` 是声明式输入/预期结果，不是可直接运行的实现，也不含可执行脚本文件。夹具中的脚本文本仅作为 Runner 输入数据；截至 2026-12-24 内核测试让启用的 10 个行为场景经真实内核与现有 QuickJS 沙箱执行，另有 4 个配置拒绝在创建传输前验证；4 个报告场景均由真实内核驱动，其中 REPORT-01–03 经报告 API 序列化并写入临时目录，REPORT-04 以不可写的报告目标验证报告写失败的内部分支（原夹具的 `failWith` 注入由缺父目录的真实 I/O 失败替代）。
- 夹具通过 mock 传输、确定性时钟和取消事件驱动；期望值只列可观察核心字段，不固定 runId/绝对时间/真实延迟。契约测试断言列出的字段相等（递归部分匹配，cases 顺序一致）、JUnit 计数/映射一致、禁止子串缺席；当前切片测试按 §8.1 覆盖已实现的内存与报告字段。

### 8.1 实现进度（2026-12-21 至 2027-01-01；v0.3.0 与 v0.3.1 均已发布）

- **切片 A（2026-12-21）**：新增库模块 `src-tauri/src/runner.rs` 与 `src-tauri/tests/runner_contract.rs`。`execute_plan` 以显式快照、同步 `RunnerTransport`、`RunnerClock` 和 `CancellationToken` 为输入；生产收发、Tauri 命令、CLI 子命令与 GUI 页面均未接入，版本号仍为 0.2.10。落地计划/快照严格校验、四层变量与 tombstone、最多 10 层模板、method/url/headers 请求构造与预请求脚本改写、真实 QuickJS 预请求/测试脚本、当次尝试隔离与最终提交、重试、bail/skipped、稳定 ID、内存 `RunResult`/摘要/退出码 0/1/2/3、响应摘要 SHA-256 与显式捕获时的基础预览脱敏。
- **切片 B（2026-12-22）**：scripts prelude 新增 `pm.execution.setNextRequest(string|null)` 与旧别名 `postman.setNextRequest`，经 `ScriptOutcome.runner_control` 交给内核；现有交互式调试结果以 `serde(skip)` 保持原形，不改变前端发送链路。内核实现 requestId 精确优先、唯一显示名回退，未知/歧义目标分别报 `next_request_not_found`/`next_request_ambiguous` 控制错误并保持默认游标，`null` 以 `next_request_stop` 正常提前结束；重访递增 occurrence；失败尝试的流程丢弃，最终尝试才生效；旧别名每次运行仅产生一条 `legacy_postman_api` 警告。`delayMs` 经可注入 `RunnerClock::wait_ms` 在用例之间实际等待（首条前/末条后不等待），`runTimeoutMs` 覆盖等待与在途请求，`SystemClock` 的 `RunDeadlineGuard` 以可停止的截止守卫中断在途运行：超时记 `run_time_limit` 错误并跳过剩余、显式取消优先并返回退出码 3；重试间隙取消也会阻止下一次发送。运行时循环达到 10000 用例后以 `case_limit`/退出码 1 终止。`RunResult.warnings` 产出结构化 `RunWarning`。
- **切片 C（2026-12-23）**：在 `src-tauri/src/runner.rs` 为 `RunnerRequest` 补充 body/auth/cookies/动态变量请求构造：body 支持 `none` / `raw` / `json` / `xml` / `html` / `urlencoded`，auth 支持 `none` / `basic` / `bearer` / `apikey`（header/query），Cookie 合并并校验，动态变量按变量集合生成确定性值且不覆盖显式作用域值；实际发送给 `RunnerTransport` 的请求与 `observedRequests` 分开，后者和捕获预览经 `privacy::scrub_secret_text` 复用脱敏且不回写传输输入。文件/表单多部分/二进制/GraphQL body 与 OAuth2 等未实现认证在创建传输前显式拒绝。新增 `src-tauri/tests/runner_request_contract.rs` 6 项真实内核集成测试（实际覆盖范围见 `docs/verification.md`），不改版本号、schema 或依赖。
- **切片 D（2026-12-24）**：新增 `src-tauri/src/report.rs`（`lib.rs` 导出 `pub mod report`）实现 §6.1/§6.2 报告契约：`RunReport::from_result` 生成 `schemaVersion`/`runId`/UTC 毫秒 `startedAt`/`finishedAt`/`status`/`exitCode`/`plan`（不含 `runtimeVariables`）/`termination`/`summary`/`cases`/`warnings` 的 JSON，`to_junit_bytes` 输出固定 JUnit 映射（testsuites/testsuite 计数、固定 `apilite.*` 类名与 `request#iteration.occurrence`、三位小数耗时、`properties` 保留 status/exitCode、failure/error/skipped 映射与 XML 1.0 转义）；`write_report_files` 先渲染并校验 `MAX_REPORT_BYTES`=16 MiB，再对每个目标以同目录临时文件 + rename 原子替换。`runner.rs` 统一最终尝试的自由文本脱敏：tainted 用例的断言名、断言错误与 `error.message` 替换为 `[REDACTED: secret read]`；运行级 warnings 与未 taint 文本先复用 `privacy::scrub_secret_text` 擦除已知 secret 变体，再按 UTF-8 边界截到 1024 字节（`tainted` 标记不进入报告）。`RunResult::mark_report_write_failed` 将结果置为 `status=error`、退出码 4、`termination.reason=report_write_failed` 并保留原 cases/summary。新增 `src-tauri/tests/runner_report_contract.rs` 4 项集成测试（REPORT-01–03 真实内核 + JSON/JUnit 落盘 + 禁止子串扫描；REPORT-04 写失败；超限 JSON 拒绝而 JUnit 仍可渲染；skipped/cancelled 与 XML 转义）及 `report.rs` 4 项单测。仍无 CLI/GUI/Tauri 入口，`persistScriptWrites=true` 仍拒绝，无 `reportCommitted` 适配器字段；不改版本号、依赖、schema 或发布物。
- **切片 E（2026-12-25）**：新增 `src-tauri/src/cli.rs`、`src-tauri/src/bin/apilite-cli.rs` 与 `src-tauri/tests/cli_contract.rs`（`lib.rs` 导出 `pub mod cli`）。`apilite-cli run --workspace <path|-> --collection <id>` 解析本地 `WorkspaceSnapshot` JSON（或 stdin），把显式参数映射为 `RunPlan` 并调用同一 `execute_plan`；支持 `--environment`、可重复 `--request`、`--iterations`、`--failure-policy`、`--max-attempts`、`--delay-ms`、`--run-timeout-ms`、`--capture`、`--preview-bytes`、`--var KEY=VALUE`、显式 `--inherit-process-env`、`--summary-only`、`--json` 与 `--junit`。stdout 默认每物化用例一行加汇总，行/总量有界且复用 `privacy::scrub_secret_text` 对已知 secret 与运行时值脱敏；stderr 脱敏截断；报告经切片 D API 写出，失败时先输出脱敏诊断再以 `mark_report_write_failed` 使摘要退出 4。参数/加载/配置错误退出 2，取消退出 3。CLI 的 reqwest `RunnerTransport` 同步适配器默认不继承进程环境、不读系统代理/Cookie、不跟随重定向，在途请求与响应体读取受 `CancellationToken`/运行截止控制，响应硬上限沿用 300 MiB；`--inherit-process-env` 仅显式开启，`--var` 优先。6 项真实二进制+本机回环 HTTP 集成测试与 6 项模块单测见 `docs/verification.md`。**边界：** 仅 Windows x64 源码二进制，未打包、未发布；接受 `WorkspaceSnapshot` JSON 而非 Postman/OpenAPI；不持久化脚本写入；无 GUI Runner/Tauri 命令、`reportCommitted`、最近运行摘要；multipart/文件上传/二进制/GraphQL body、OAuth2 仍不支持/拒绝；真实 OS 信号和 stdin 未作为专门集成验收项。
- **切片 F（2026-12-28）**：新增 `src-tauri/src/runner_progress.rs`（`lib.rs` 导出 `pub mod runner_progress`），实现有界、非阻塞的进度观察：`RunProgress` 默认保留 256 条、请求容量夹取到 1–1024，事件为 `runStarted`/`caseStarted`/`retryScheduled`/`caseFinished`/`runFinished`，只含计划数、稳定 ID、状态、闭集原因、尝试数与摘要，绝不含请求/响应、预览、脚本、警告或原始错误；新 `runStarted` 重置环与计数，`snapshot`/`drain` 返回单调序列号与累计丢弃数，`drain` 不清 `dropped`。`execute_plan_with_progress` 是同一内核的可选观察入口；原 `execute_plan` 无额外回归，取消/超时/重试/失败均只产生唯一用例终态（`CaseStarted` 后必有终态，或在无发送的预取消/无效配置场景按约定产出 skipped/无事件）。`report.rs` 新增 `RecentRunSummary`（非空稳定 `runId`、UTC 时间、状态、退出码、计数）与 `RecentRunHistory`（进程内、最新在前、硬上限 50、无 secret/用例明细/原始错误）；`commit_run_report` 返回 `Ok` 才表示报告已提交，写失败时返回 `Err`、将结果标记为 Error/退出码 4/`report_write_failed` 并保留原 cases/summary；`write_report_files` 先校验重复目标与完整 staging，再以备份-切换-失败回滚处理多个目标，错误时不得留下半成品。该切片仍无 Tauri 命令、GUI/CLI 接入或前端变化，未实现 `reportCommitted`/`persistScriptWrites` 持久化或跨进程历史；未改版本号、依赖、schema、打包/签名或发布物。
- **切片 G（2026-12-29，后端适配器）**：新增 `src-tauri/src/runner_service.rs`（`lib.rs` 导出 `pub mod runner_service`）。`RunnerService::start(plan, workspace)` 在创建线程/传输前同步调用 `runner::validate_run_plan`；进程内同一时间最多一个运行，忙时返回 `runner_busy`，终态后新运行递增 `run-<16 位十六进制>` 编号并替换旧运行；`poll(runId)` 返回 `runId`、`running`/`cancelling`/`completed` 阶段、有界进度快照与至多一个 `result`/`failure`，旧或错误 ID 返回 `runner_not_found`，不串用另一轮数据；`cancel(runId)` 只设置共享内核取消令牌并幂等返回 `accepted`，不自行写入终态。worker 中通过工厂取得与 CLI 相同的受限 `ReqwestTransport`（`cli::new_runner_transport` 仅作 crate 内封装），复用 `execute_plan_with_progress`、`SystemClock` 和 `RunProgress`，以 `catch_unwind` 将意外 panic 收敛为稳定的 `runner_panic`/退出码 4 且不复制 panic 文本；正常结果保留内核 `RunResult`，配置类错误保留内核退出码。`RunnerService`/`ActiveRun` 的 drop 取消并 join worker；`AppState` 新增 `Arc<RunnerService>`，窗口关闭与进程退出调用 `cancel_all`。`commands.rs` 以 `#[tauri::command(async)]` 注册 `runner_start`/`runner_poll`/`runner_cancel`，使校验、快照与序列化不占用原生事件循环。新增 `src-tauri/tests/runner_service_contract.rs` 4 项真实服务契约测试（正常完成/进度终态/取消幂等；忙态/取消/替换后旧 ID 失效；无效计划不创建 worker 且不消耗编号；worker panic 收敛为稳定失败且不泄露负载）。**边界：** 本轮只完成后端适配器，前端尚未调用这三个命令，也无 Runner 页面或 IPC 类型；尚未接入报告写出/`RecentRunHistory`、`reportCommitted`、`persistScriptWrites` 或跨进程历史；未改版本号、依赖、schema、打包/签名/更新配置或发布物。测试总数 313（Web 125 + Rust 172 + E2E 16）；E2E 仅对已安装 v0.2.10 基线回归，不证明新命令被 UI 调用。
- **切片 H（2026-12-30，前端 IPC 与按需加载 Runner UI）**：`src/types.ts` 补齐 `RunnerRunPlan`/`RunnerWorkspace`/进度事件/结果/失败等契约类型；`src/lib/ipc.ts` 将 `runnerStart(plan, workspace)`、`runnerPoll(runId)`、`runnerCancel(runId)` 映射到 Tauri 命令；`src/lib/runnerWorkspace.ts` 只投影当前已启用的集合/环境/全局变量、请求头/认证/body/脚本与保存的集合请求，剥离编辑器元数据并保留源值供共享内核处理变量优先级与脱敏。`src/components/RunnerDialog.tsx` 通过 `React.lazy` 从 `App.tsx` 按需加载：支持集合/环境/请求多选、迭代 1–10000、最大尝试 1–5、重试间隔 0–60000 ms、运行超时 1–1800 秒、continue/bail、none/failures/all，前端限制请求数×迭代≤10000，并发固定 1、预览字节固定 2048、不继承环境变量、不持久化脚本写入。每次运行开始时由当前 store 构造一次不可变工作区快照，随后锁定配置；开始/取消/轮询按 `runId` 对账，忽略已停止轮询或切换阶段后的过期响应，每 100 ms 轮询（失败退避 1 秒继续），运行/取消中锁定配置与关闭，显示取消中、`runner_panic` 等失败、终态汇总/警告、失败断言及脱敏预览；丢弃/读取失败给出显式提示。`src/store.ts` 与 `CommandPalette` 提供“运行集合”入口。结果仅保存在当前弹窗内存，不写报告文件/历史/数据库或脚本变量；`reportCommitted`、持久化及跨进程历史仍未接入。新增工作区投影 2 项、组件 5 项测试并扩展命令面板测试（现 6 项）。**边界：** 本地 `npm run verify`、fmt/clippy、已安装 v0.2.10 的 16 项 E2E 旧功能回归通过（Web 133 + Rust 172 + E2E 16 = 321），但未做真实 WebView 调用新命令的动态验收，E2E 不证明 Runner UI 随 0.2.10 安装包可用；未改版本号、依赖、schema、打包/签名配置或发布物。
- **切片 I（2026-12-31，GUI 报告与最近运行接入）**：`runner.rs` 的 `RunResult` 增加 `report_committed`（报告 JSON 不包含该运行态字段）；`report::commit_run_report` 成功或无目标提交时置 true、写失败置 false 并记录失败摘要。`runner_service.rs` 新增 `RunnerReportOptions`、`start_with_reports(plan, workspace, reports)` 与 `history()`：worker 创建前同步拒绝空白路径、无文件名、以及 Windows 小写/分隔符/`.` 等词法等价重复目标（`runner_report_path_empty`/`runner_report_path_invalid`/`runner_report_path_duplicate`）；worker 在内核结束后、终态可观察前提交可选 JSON/JUnit 报告并写入 `RecentRunHistory`（最多 50 条、最新在前、仅安全摘要）；报告写失败保留原目标并呈现 `status=error`/退出码 4/`report_write_failed` 与 `reportCommitted=false`，无目标也记录摘要作为无写盘提交边界。`commands.rs` 的 `runner_start` 接受可选 `reports`，新增并注册 `runner_history`；`cli.rs` 复用 `commit_run_report` 但不写最近历史。`RunnerDialog` 通过原生保存对话框选择/清除 JSON 与 JUnit 路径、前端拦截相同路径、终态显示报告已提交或写入失败，并展示当前进程最近运行摘要。服务契约增至 7 项、RunnerDialog 组件测试增至 8 项；本地 `npm run verify`、fmt、clippy `-D warnings` 与已安装 v0.2.10 的 16 项旧桌面 E2E 通过（Web 136 + Rust 175 + E2E 16 = 327）。**边界：** GUI 报告仅经用户显式选择的本地路径写出，不写入 `WorkspaceSnapshot`；最近摘要不持久化、重启清空；`persistScriptWrites=true` 仍拒绝；未做真实 WebView/安装包动态验收，未打 tag、未构建或发布安装包。
- **发布验收（2026-12-31）**：版本同步为 `0.3.0`，`src-tauri/Cargo.toml` 添加 `default-run = "apilite"` 修复多二进制发行构建；`npm run release` 生成 NSIS 安装包、签名与更新清单，静默安装后 `ProductVersion/FileVersion=0.3.0`。在已安装应用上，`npm run test:e2e`（16 条既有链路）与新增 `npm run test:e2e:runner` 全部通过，后者真实驱动 Runner 对话框并验证通过/断言失败/取消、Tauri JSON/JUnit 报告写入、哨兵未泄漏、写失败不替换旧文件、等价重复目标前置拒绝以及最近运行历史刷新。安装包与独立 `apilite-cli.exe` 资产随 v0.3.0 Release 发布；发布哈希与命令行细节见 `docs/verification.md`。
- **切片 J（2027-01-01，v0.3.1 已发布，HTML 报告与三分支提交）**：`report.rs` 增加只读 `to_html_bytes`（自包含、无脚本/外链、CSP、固定闭集 class、动态字段转义与非法控制字符清理、只复用既有脱敏/截断字段、16 MiB 上限）；`RunnerReportOptions`/CLI `--html`/桌面 `htmlPath` 增加第三目标，`path_key` 修正 Windows 词法路径等价判断，三格式统一先行校验重复并沿用 `write_report_files` 全部暂存—切换—失败回滚。`RunnerDialog` 增加 HTML 保存路径、冲突提示与提交状态；服务/CLI/报告契约和 `test:e2e:runner` 覆盖 HTML 成功、越权哨兵扫描、失败回滚与重复目标拒绝。本地验证 Web **136**、Rust **177**（127 单测 + 15 内核 + 6 CLI + 6 请求构造 + 16 报告 + 7 服务）、fmt 与 clippy `-D warnings` 通过；版本号同步 `0.3.1`。**发布验收：** PR #26（merge `3400b744e8384ffed8eb2f5f6be08f76116cb182`）、CI run `53007317613` 全绿；annotated tag `v0.3.1` 指向该提交。最终安装包 `ApiLite_0.3.1_x64-setup.exe` 9,807,857 B / SHA-256 `11169C6F2D82FA1065637FE40427253A844AA386F5285D4EA23F35063BA4E147` 与独立 CLI 8,971,264 B / SHA-256 `F94CD6890FAB3C0AA0A4D384FFF8AC95C0476878F3C8BC2D4E0388EF64A62C64` 已发布；静默安装后版本为 0.3.1，16 条旧桌面 E2E 与 6 组 Runner E2E（含三目标 HTML 写入、回滚与重复目标拒绝）全部通过，公开资产和更新清单核对一致。**边界：** 不改 JSON/JUnit schema、数据库、依赖、Runner 执行语义、`persistScriptWrites` 或跨进程历史；仍只支持本地显式输出的静态报告，不做在线查看服务、实时刷新或加密 HTML。
- 已由真实内核与现有 QuickJS 沙箱执行并通过的夹具：`VAR-01`、`ASSERT-01`、`ASSERT-02`、`ERR-01`、`ERR-02`、`ERR-03`、`FLOW-01`–`FLOW-04`（请求/响应经确定性 mock 传输，不访问网络）、`CONFIG-01`–`CONFIG-04`（在创建传输调用前以退出码 2 拒绝），以及 `REPORT-01`–`REPORT-03`（真实内核 + 报告 API 落盘到临时目录）与 `REPORT-04`（缺父目录触发写失败后的 4/error 结果）。18 个场景均已启用；CLI 切片不新增夹具，其 6 项契约测试以最小快照和真实二进制覆盖适配器闭环；future checks 中依赖 CLI/GUI 消费者、`reportCommitted` 字段或 stdout/stderr 的检查仍不计为通过。
- 当前实现边界：v0.3.1 已覆盖无文件/无交互授权的请求构造（`none`/`raw`/`json`/`xml`/`html`/`urlencoded` body、`none`/`basic`/`bearer`/`apikey` 认证、Cookie 与动态变量）、内存结果/报告、独立 CLI、有界进度观察、进程内运行摘要、Tauri 后端单运行服务、按需加载 Runner UI/IPC、GUI 报告写入与最近摘要接入，以及自包含只读 HTML 报告与 JSON/JUnit/HTML 三目标原子提交/回滚；文件上传、表单多部分、二进制/GraphQL body、OAuth2 授权流和完整 `pm.*` 动态 API 仍不支持并显式拒绝；`persistScriptWrites=true` 仍显式拒绝。跨进程历史未实现。`junit` 断言只用于报告/进度契约测试，既有 `runner_contract.rs` 匹配器仍跳过 `junit`/`reportCommitted`/`persistenceMutations`。
- 发布完成：v0.3.0 的共享 Runner 能力已完成完整构建、真实安装、旧功能回归与 Runner 动态验收并发布；v0.3.1 的 HTML 报告与三目标提交已按同一门禁完成最终构建、安装、16 条旧桌面 E2E + 6 组 Runner E2E 与 Release 公开资产核对并发布；后续版本按新的已批准路线推进，不在本 ADR 中扩大范围。

## 影响

- 现有单次发送继续可用；Runner CLI 与 GUI Runner 必须把变量/请求构造/断言/脱敏收敛到内核，禁止复制第二套规则。现有 `history`/schema 在 v0.3.0 不变。`apilite-cli` 与按需 Runner UI 已随 v0.3.0 提供：CLI 作为独立 Windows x64 资产发布并只接受 `WorkspaceSnapshot` JSON；UI 随桌面安装包发布并直接投影当前工作区；二者不替代既有 GUI 调试发送。
- 用户可预期：失败不会静默变绿，报告写入失败退出 4，取消退出 3，配置错误退出 2，空选择不返回 0；脚本写变量默认只活到本次运行结束，循环有界，秘密不会因默认报告或错误文本落盘。
- 代价：`concurrency>1`、HTML/CSV、重试退避、旧 `postman.*` 全量兼容、持久化开关的 UI 不在本切片；JUnit 取消只用 skipped+properties 表达。上述均不得在文档中写成已支持。
