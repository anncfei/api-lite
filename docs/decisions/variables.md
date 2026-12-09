# ADR-0001：脚本变量作用域与持久化

- 状态：已接受（v0.2.2）
- 日期：2026-12-09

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

### 变量优先级

运行时解析优先级保持不变：

```
runtime > environment > collection > globals
```

Runner 在 v0.3 必须使用 runtime 作用域承载迭代数据，禁止走 environment/collection 持久化路径。

## 影响

- 脚本的副作用从“基本不落地”变成“有明确作用域和时机”，用户可预期。
- 需要 `ScriptOutcome`、`HttpEvent::Done`、`src/types.ts` 同时增加 `removed*` 与 `warnings` 字段。
- 需要为 `pm.environment.set`、`pm.collectionVariables.set`、`pm.globals.set`、`unset`、无 active 环境降级、Error 不持久化编写回归测试。
- 旧脚本如果依赖“变量不持久化”，升级后行为会改变；CHANGELOG 必须写明。
