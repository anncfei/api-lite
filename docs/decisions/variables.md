# ADR-0001：脚本变量作用域与持久化

- 状态：已接受（v0.2.3 修订）
- 日期：2026-12-09（v0.2.2）；2026-12-10（v0.2.3）

## 背景

ApiLite 的预请求/测试脚本通过 `pm.variables`、`pm.environment`、`pm.collectionVariables`、`pm.globals` 读写变量。v0.2.1 只有 `pm.globals` 的改动会被部分写回，其余作用域在请求结束后丢失；同时环境变量可能包含 secret，不能因为脚本执行而静默覆盖。

v0.3 的 Runner 会重复执行同一请求，如果把迭代变量写进 environment/collection，会把临时值永久污染用户数据。

## 决策

| API | 作用域 | 生命周期 | 是否持久化 |
| --- | --- | --- | --- |
| `pm.variables` | 当前标签页 runtime | 标签页存在期间 | 否，永不持久化 |
| `pm.environment` | 当前激活环境 | 环境存在期间 | 是，请求成功后保存 |
| `pm.collectionVariables` | 请求所属集合 | 集合存在期间 | 是，请求成功后保存 |
| `pm.globals` | 全局 | 全局设置存在期间 | 是，请求成功后保存 |

### 应用时机

- **预请求脚本**：只修改本次请求的实际参数和当前运行态，不立即写数据库。
- **测试脚本**：请求已完成，脚本执行成功（即使断言失败）后应用变更。
- **Error / 取消**：不应用任何持久化变更；runtime 变更也随请求终止丢弃。
- **持久化失败**：HTTP 结果仍然成功；Done 中带 `historyError`/warning，前端提示“变量保存失败”。

### 未选择作用域时

- 没有 active environment 时，`pm.environment.set` 降级写入 `tab.runtimeVars`，并返回 warning。
- 请求不属于任何集合时，`pm.collectionVariables.set` 降级写入 runtime，并返回 warning。
- 降级不写入数据库，避免创建“隐形环境”。

### unset 语义

- `unset` 必须产生 tombstone，否则“脚本未改这个变量”和“脚本删除了这个变量”无法区分。
- 前端按 `removed*` 列表删除，再按 set 列表合并。
- tombstone 只对本次请求的变更集有效，不删除数据库中本来就存在的其他变量。
- `unset(k)` 后同一脚本内 `get(k)` 必须返回 `undefined`；不能回退到请求开始时的值。

### v0.2.3：delta 与请求快照

脚本引擎返回的是 **delta + tombstone**，不是全量作用域。整条链路必须保持这个契约：

1. 预请求脚本的 delta 合并进本次请求的执行作用域，`Tests` 能看到预请求的修改。
2. `Tests` 的 delta 再合并进执行作用域；成功才积累到本次请求的变更集。
3. `Done` 只回传本次请求累计的 delta/removed，不回传执行基线。前端把这些变更合并到当前标签/环境/集合/全局，避免用全量覆盖并发删除的键。
4. 预请求脚本失败：丢弃该脚本的全部变量副作用，返回 Error，不写历史、不持久化。
5. `Tests` 脚本失败（顶层异常）：保留预请求已成功的变更；丢弃 `Tests` 脚本自身的变量副作用，只记录测试失败与 warning。

### 请求时环境捕获

- `SendArgs` 和 `Done` 都携带发送时激活环境的 `environmentId`。
- 请求进行中切换环境，`Done` 仍写回发送时的环境，不写当前激活环境。
- 发送时没有激活环境：`pm.environment` 降级到 runtime，并产生 warning。
- 发送时的环境在请求完成前被删除：环境变量变更降级到当前标签 runtime，并产生 warning；不写入其他环境。

### 变量优先级

运行时解析优先级保持不变：

```
runtime > environment > collection > globals
```

Runner 在 v0.3 必须使用 runtime 作用域承载迭代数据，禁止走 environment/collection 持久化路径。

### v0.2.4：原子应用 delta

v0.2.3 仍由前端把本地合并后的**全量变量数组**通过 `environment_save` / `collection_save` / `settings_set` 写回。并发请求完成时，“读旧快照 → 合并 → 全量写”会互相覆盖对方新增的键。

v0.2.4 增加后端命令：

```text
variables_apply(scope, id, set: Record<string,string>, removed: string[]) -> bool
```

- `scope` 为 `environment` / `collection` / `global`；`id` 对 global 为 `null`。
- 读、解密、合并、加密、写回在同一个数据库锁/事务内完成，不同请求的 delta 不会互相覆盖。
- 合并规则与前端一致：removal 优先；已有变量保留 `id`/`secret`/`description`，仅更新值与 `enabled=true`；新变量补 `id`、`enabled=true`、`secret=false`。
- 返回 `false` 表示目标已被删除；前端提示并把环境变更降级到当前标签的 runtime，不写入其他环境/集合。
- 前端仍在本地即时合并，避免等待 IPC；持久化只发送本次 delta，不再全量 upsert。

## 影响

- 脚本的副作用从“基本不落地”变成“有明确作用域和时机”，用户可预期。
- 需要 `ScriptOutcome`、`HttpEvent::Done`、`src/types.ts` 同时增加 `removed*` 与 `warnings` 字段。
- 需要为 `pm.environment.set`、`pm.collectionVariables.set`、`pm.globals.set`、`unset`、无 active 环境降级、Error 不持久化编写回归测试。
- 旧脚本如果依赖“变量不持久化”，升级后行为会改变；CHANGELOG 必须写明。

### v0.2.5：名称校验与 save 修订号

- enabled 变量名必须非空且在环境/集合/全局内唯一；disabled 重复允许。编辑器与后端保存命令都执行校验，后端是最终边界。
- 环境、集合、全局变量保存携带修订号；保存时修订号不一致返回冲突，不覆盖其他窗口的修改。`variables_apply` 仍按 delta 原子合并。
- 脚本写回的 secret 标记来自前端保存的 secret 集合/变量来源；仅新创建且名称未标记 secret 的变量保持普通变量。Done 中的 `variable_secret_updates` 供前端维护本地 secret 标记。
- secret 变量解析保留 taint 元数据，`safeRequest` 使用实际 secret 值做历史脱敏，运行时请求仍发送真实值。

### v0.2.6：secret 来源、短值策略与写回修订号

- 变量解析和 secret 来源统一按 `runtime > environment > collection > globals` 建立生效值与生效 owner；`collectVariables` 的 secret 标记顺序与值解析顺序一致，`secretValues` 只取当前生效 owner 且标记为 secret 的值。safe URL/headers/body/form 字段都使用同一来源信息，Basic/Bearer/API Key 与 query auth 引用短 secret 时仍通过 taint 整体脱敏。
- `MIN_SECRET_SCRUB_LEN = 4`：空或仅空白的 secret 值、少于 4 个字符的新 secret 值在前后端保存时均被拒绝（既有短值读取不报错）；值级擦除与变体只处理可用 secret，短/空 secret 仅依赖引用级 taint。脚本 `__isSecret` 改为精确匹配，不再用子串命中常见短值。
- secret 变体覆盖字面值、与 `encodeURIComponent` 对齐的 percent-encoding、标准 base64、无 padding base64url 和 JSON 转义，前后端固定向量保持一致。
- `variables_apply` 返回 `{ applied, revision }`：资源不存在为 `applied=false, revision=null`；无变更但资源存在返回当前 revision；成功写入返回单调递增 revision（global 以 `globalVariablesRevision` 为准）。`db.blocking` 调用方不再持有数据库锁跨 await；并发串行 apply 保持顺序，前端按 `(scope,id)` 队列调用。
- 前端 Done 乐观合并后同步 apply revision（取最大值，防乱序回退）；`applied=false` 或 IPC 失败时重新加载对应 scope 并提示“脚本变量未保存”，不保留陈旧 revision。
- 环境/集合/全局变量草稿只在弹窗打开或切换对象时初始化；外部变更通过 `reconcileVariableDraft` 纯函数合并：仅远端变更自动合入并更新 base revision，仅本地变更保留，同 key 双向修改产生冲突并要求用户显式选择“重新加载”或“保留我的”，不存在冲突时不产生误报 `CONFLICT`。
