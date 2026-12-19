# Runner 执行契约 fixtures

本目录是 [ADR-0005](../../../docs/decisions/runner.md) 的**可执行数据规范**，目标版本 **v0.3.0**。当前状态是 **contract-only**：文件只声明输入与可观察结果，本项目还没有 Runner 执行内核、报告生成器或 CLI `run`；本目录的 JSON 不会被应用加载、执行或联网，其中的脚本字段只是未来交给 QuickJS 沙箱的输入文本。

- 需求编号（`RUN-*`）、fixture 覆盖关系和目标实现切片见 [`manifest.json`](manifest.json)。
- 本目录不含真实凭据；REPORT-03 使用明显合成的 sentinel，只为验证脱敏规则。

## 文件

| 文件 | suite | 场景 |
| --- | --- | --- |
| `01-variable-precedence.json` | variables | `VAR-01` 作用域优先级、递归解析、脚本生效视图、未知占位符保留 |
| `02-assertions-and-ids.json` | assertions | `ASSERT-01` 重名断言稳定编号；`ASSERT-02` HTTP 500 不自动判失败、零断言通过 |
| `03-failures-and-cancellation.json` | failures | `ERR-01` 连接失败；`ERR-02` 脚本超时回滚；`ERR-03` 取消与单一终态 |
| `04-flow-bail-retry.json` | flow | `FLOW-01` 多迭代；`FLOW-02` `setNextRequest`/循环/null；`FLOW-03` 名称歧义；`FLOW-04` 重试隔离与 bail |
| `05-reports-and-redaction.json` | reports | `REPORT-01` 默认省略预览+size/hash；`REPORT-02` 仅失败捕获与截断；`REPORT-03` 变体脱敏+taint；`REPORT-04` 报告落盘失败 |
| `06-limits-and-config.json` | config | `CONFIG-01` 零用例；`CONFIG-02` 静态计划超限；`CONFIG-03` 并发不支持的配置；`CONFIG-04` 非法尝试次数 |

共 6 个 suite、18 个场景、12 个需求编号（`RUN-*`）。`manifest.json` 还列出 41 项尚未落成自动化的后续检查；它们不是已通过测试。

## 夹具格式 `apilite.runner.fixture/v1`

每个 `*.json` 顶层为：

```json
{
  "schemaVersion": "apilite.runner.fixture/v1",
  "suite": "variables",
  "scenarios": []
}
```

每个场景的字段：

| 字段 | 含义 |
| --- | --- |
| `id` / `title` / `requirements` | 稳定场景 ID、说明、映射到的 manifest 需求编号；`requirements` 至少一项且必须与 manifest 双向一致 |
| `plan` | `RunPlan` 的输入子集；省略字段使用 ADR §3.1 的默认值，例如 `iterations=1`、`maxAttempts=1`、`failurePolicy="continue"`、`capture="none"`、`previewBytes=2048`、`persistScriptWrites=false`。`runtimeVariables` 只作为输入的显式 runtime 覆盖，绝不进入报告 |
| `workspace` | 输入 `WorkspaceSnapshot`：`globals: [{key,value,secret?}]`、`environments: [{id,name,variables}]`、`collections: [{id,name,variables,requests}]`；请求字段为 `id/name/method/url/headers[{key,value}]/scripts{enabled,preRequest,tests}`。ID 为不透明字符串，夹具不依赖数据库 |
| `transport` | 确定性 mock 传输匹配项数组。每项含 `match: {requestId,iteration,occurrence,attempt}`，以及互斥的 `response` 或 `failure`。`response` 为 `{status,headers:[{key,value}],body}`（body 是已完整解码的 UTF-8 文本，字节数按其 UTF-8 编码计算）；`failure` 为 `{code,message}` 模拟传输层失败。匹配按身份字段、不是位置队列，未被匹配的条目允许存在 |
| `events` | 取消事件数组：`{when:"attempt_started", target:{requestId,iteration,occurrence,attempt}, action:"cancel"}`。`attempt_started` 表示尝试在发请求/脚本前已物化；未来测试用品或事件驱动取消，不靠真实延迟 |
| `reportSink` | 仅 REPORT-04：`{format:"json", failWith:{code,message}}` 注入报告目标写入失败 |
| `expected` | 目标可观察结果；运行时场景或配置拒绝场景见下 |

夹具中的 `runner.invalid` 主机只作语义占位，不应被解析或访问；测试用 mock 传输/假时钟，不需要网络。

## 预期结果如何断言

`expected` 是**逐层部分匹配**，不是“把整个对象省略的字段补默认值”：

1. 预期中写出的标量必须严格相等（字符串区分大小写，状态/原因/错误码是稳定枚举）；`null` 表示实际值必须为 `null`；`true/false` 必须严格为该布尔值。
2. 预期对象只约束列出的键；实际对象可以含额外键（例如真实报告必填的 `runId`、`startedAt`、`finishedAt`、`durationMs`、`plan`）。未列出的键不约束，但报告中 ADR §6.1 规定的必填字段仍必须存在。
3. 预期数组要求**长度、顺序、每个元素**均匹配；数组中的对象同上逐层部分匹配。所以 `warnings: []` 是“恰好无警告”，`assertions: []` 是“恰好零断言”，不是“忽略”。
4. 未列出的动态值（UUID、绝对时间、真实耗时、`termination.message`、断言失败文本、warning message、未列出的实际响应头等）不得被夹具硬编码。

未来夹具驱动器至少检查以下内容。

### 运行时场景

- `exitCode`、`status`、`termination.reason`；
- `summary` 的全部列出的计数：`total/passed/failed/error/skipped/cancelled/attempts/retries/assertions.total|passed|failed`；
- `cases` 的顺序与长度、每个 `caseId`，以及列出的 `collectionId/requestId/iteration/occurrence/status/reason/attempts/retries/assertions/response/responsePreview/previewOmittedReason/error`；
- `warnings` 列出的 warning `code`（同一次运行去重、首次出现顺序）；
- `reportCommitted`：真实报告是否提交成功（`false` 时不得留下可被误认为成功/半成品的文件）；`persistenceMutations` 为本地数据库/持久化 delta 写入次数，全部运行时夹具要求 `0`；
- 有 `junit` 时，报告落盘成功且对应 JUnit XML 的 `tests/failures/errors/skipped/exitCode/status` 与每个 `<testcase>` 的派生名称序列（`<requestId>#<iteration>.<occurrence>`）一致。`skipped` 计数包含 `cancelled`。`REPORT-04` 报告写入失败，不要求 JUnit；
- `VAR-01` 的 `observedRequests`：忽略多余请求头；列出的 `requestId/iteration/occurrence/attempt/method/url` 精确匹配，`headers` 中每个列名（HTTP 头名大小写不敏感）存在且值精确相等。`headers` 比较不要求实际头顺序；`observedRequests` 整体顺序有意义。

### 配置拒绝场景

`CONFIG-*` 的预期为：

```json
{
  "rejected": true,
  "exitCode": 2,
  "errorCode": "NO_CASES",
  "casesExecuted": 0,
  "reportCommitted": false,
  "persistenceMutations": 0
}
```

- 必须在执行任何请求/脚本、发生任何持久化之前拒绝；没有传输调用，不提交报告；
- `errorCode` 是规范化校验/执行入口返回的稳定诊断码，也是 CLI stderr 要暴露的机器可读原因（不是报告文件中的字段，因为此时没有报告）。`INVALID_WORKSPACE` 的触发属 ADR §3.1 约定；当前四个拒绝向量覆盖 `NO_CASES`、`PLAN_TOO_LARGE`、`UNSUPPORTED_CONCURRENCY`、`INVALID_PLAN`；
- `REPORT-04` 另有 `errorCode: "report_write_failed"`，语义相同：报告未提交时适配器必须明确给出，CLI 必须据此返回 4 并在 stderr 说明；不能把拒绝/报告 IO 失败伪装成成功或普通断言失败。

### 敏感数据扫描（REPORT-03 等）

- `forbiddenSubstrings` 是未来测试运行后必须对**真实生成的 JSON 报告、JUnit、stdout、stderr** 扫描的字符串集合：合成 sentinel 的字面量、percent 编码、标准 base64、base64url 变体都不得出现。扫描对象不是夹具文件或 `expected` 元数据本身（本文件与夹具必然包含 sentinel 同时作为输入和预期禁止集合）。
- 期望的 `responsePreview.text`、`assertions[].name`、`assertions[].error`、`error.message` 已是脱敏后的目标文本：`echo` 请求的四个正文变体全部替换为 `[REDACTED]`；读取 secret 后抛错的尝试中，断言名/错误文本的目标是稳定的 `[REDACTED: secret read]`，响应预览为 `null` 且 `previewOmittedReason="secret_taint"`。
- 部署/驱动测试不得把整个 `expected`、fixture `workspace`、mock 请求/响应或原始错误对象写进报告；它们只作为测试断言数据。

## 已知不在本切片

执行内核、mock 传输运行时、脚本沙箱、真实报告写入器、CLI `run`、Runner UI、持久化开关 UI 与全部 `futureChecks` 都**尚未实现**。本目录不改变 `package.json` 版本或已有发布产物；当前可运行门禁仍只证明既有 v0.2.10 行为及新增契约夹具数据/映射自洽，不能证明 Runner/CLI 已可用。
