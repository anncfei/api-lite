# ADR-0002：历史记录隐私分级与旧数据迁移

- 状态：已接受（v0.2.6 修订）
- 日期：2026-12-09（v0.2.2）；2026-12-10（v0.2.3）；2026-12-15（v0.2.5）；2026-12-16（v0.2.6）

## 背景

v0.2.1 的 history 保存完整请求快照，包括 `Authorization`、`Cookie`、API key、URL 中的 token 和请求体。用户会导出/备份数据，明文凭据会随历史一起泄露。

v0.2.3 计划支持历史重放，因此不能简单删除 history；需要在保留可用元数据的同时默认去掉凭据。

## 决策

新增设置 `historyDetailLevel`：

- `redacted`（默认）：保留请求骨架，敏感值打码。
- `metadata`：只保留非敏感标量元数据（`id`、`method`、`status`、`statusText`、`durationMs`、`size`、`contentType`、`createdAt` 等），不保存 URL（host/path/query/fragment）、名称、headers、body、response、脚本或测试结果。

不提供 `full`。需要完整请求的用户应在发送前手动导出；v0.3 再评估“完整详情 + 加密”的方案。

## 脱敏规则

### 请求头

以下 header 的值替换为 `[REDACTED]`，header 名保留：

```
authorization, proxy-authorization, cookie, set-cookie,
x-api-key, api-key, x-auth-token, x-csrf-token, x-xsrf-token,
x-access-token, x-client-secret
```

### 代理与脚本

- `settings.proxy` 若是带 userinfo 的 URL，按 URL 规则清空 userinfo。
- `settings.proxyPassword`、`settings.proxyUsername` 按敏感键打码。
- 历史不保存 `request.scripts` 源码（脚本可能包含硬编码 token）；只保留 `scripts.enabled` 与脚本长度，或整体省略。

### 测试结果

- 历史中的 `tests` 只保留 `{name, passed}`；`error` 文本丢弃或写 `[REDACTED]`，避免断言消息回显 Authorization/Cookie。

### URL

保留 scheme/host/path，**清空 userinfo**（`https://user:pass@host` 中的用户名/密码不能进入历史）；只对 query 中敏感参数的值打码。敏感参数名匹配：

```
password, passwd, pwd, secret, client_secret, token, access_token,
refresh_token, id_token, api_key, apikey, key, session, signature, sign
```

### 请求体

- `json` / `graphql`：解析 JSON 后递归脱敏敏感 key；解析失败则整体 `[REDACTED]`。
- `urlencoded`：按字段名脱敏。
- `formdata`：字段值脱敏，文件路径/文件名替换为 `[FILE]`。
- `raw` / `xml` / `html`：整段替换为 `[REDACTED: 非结构化请求体]`，避免误存 token。
- `binary`：保留模式，路径替换为 `[FILE]`。

### 响应预览

- 仅当响应是合法 JSON 时保留，并递归脱敏。
- 非 JSON 预览置空，避免文本中夹带 token。

### 认证与 Cookie

- `request.auth` 中 basic 的 password、bearer 的 token、apikey 的 value 全部打码。
- 不保存 `cookies` 响应数据到 history。

## 迁移

- `user_version` 从 2 升到 3；事务内遍历全部 history 并原地脱敏。
- 迁移前统一备份为 `backups/pre-v3-*.db`；备份失败则拒绝迁移。
- 不可解析的历史行替换为最小安全结构，并记录日志。
- 迁移不删除历史记录；`metadata` 只影响新记录，旧记录已按 redacted 处理。

### v0.2.3：迁移备份保留策略

迁移备份包含迁移前的旧数据，可能仍有明文凭据，**不能当作普通备份自动轮转**：

- `pre-v3-*` 永不自动删除；普通 `apilite-*` 备份仍按数量轮转。
- 设置页标识“迁移前备份”，并显示“包含旧版本数据，仅用于回滚”的提示。
- 只有用户显式删除某个迁移备份并二次确认后才删除；不提供批量清理，不设置静默定时清理。
- 超过 30 天只提示“建议复核”，不自动删。
- 恢复迁移备份仍允许；恢复后重新走 v3 迁移。

### v0.2.4：补齐规则与迁移备份 UX

- 敏感键改为“精确键 + 后缀匹配”：`apiToken`、`auth_token`、`clientSecret`、`X-Amz-Security-Token`、`subscription-key` 等变体都命中；后缀命中不再要求值长度 ≥ 8，避免脚本加密后的短密文漏网。
- 测试结果名称统一写成 `测试 N`，不保存脚本动态生成的名称，避免名称本身回显凭据。
- 迁移前备份删除改为“逐条 + 二次确认”：不提供批量清理按钮，避免误删唯一回滚点；普通备份仍自动轮转。
- 搜索使用 `LIKE ... ESCAPE '\'`，用户输入的 `%` / `_` 按字面量匹配。

## 影响

- 旧历史打开后敏感值显示为 `[REDACTED]`，部分请求不能直接重放；这是有意的安全取舍。
- `db.rs:history_add`、备份、导出共用 `redact.rs`，避免多处规则漂移。
- 需要 v2→v3 迁移测试，断言 `Authorization`、`Cookie`、API key、URL token、JSON body secret 不出现在新库中。
- 需要“完整 history 行序列化后无明文”的回归，覆盖 URL userinfo、proxy、scripts、tests error。

### v0.2.5：secret 来源与 v3 既有历史

- 前端解析变量时保留 `secret` 来源/tag；请求仍使用真实值发送，持久化前生成独立安全快照，按实际 secret 值对 URL、任意 header 名及结构化 body 做替换，不再只依赖 key-name allowlist。
- `metadata` 档位只保留 method/status/耗时/大小/错误等标量元数据，不保存 URL、headers、body、脚本或测试输出；`redacted` 档位保存安全快照与脱敏后的展示字段。
- 数据库升级到 `user_version=4`。已有 v3 历史在新库中先标记为 `pending_legacy`，启动弹窗要求用户显式选择：
  - 清空历史；
  - 降级为 metadata（清空已有内容并切换档位）；
  - 显式创建 `backups/pre-v4-sensitive-*.db` 旧库副本后再处理。
- 迁移不自动复制旧库到普通备份，不把含旧历史数据库加入普通轮转；`pre-v4-sensitive-*` 仅在明确确认和删除时清理。
- 恢复含旧历史的备份需要显式确认；旧备份恢复后仍按 v4 迁移规则处理。

### v0.2.6：metadata 隐私契约、fragment 与 pending 期写入

- `metadata` 档位在 `redact_history` 中只保留标量元数据：删除顶层 `url`、`name`、`response`、`tests`、`headers`、`body`、`auth`、`scripts`、`cookies`，`request` 归一为 `{id, method}`，不再保存 host/path/query/fragment；未知档位仍回退到更严格的 metadata 规则。
- `redact_url` 始终移除 fragment（包括无法完整解析 URL 的 best-effort `#` 截断），避免 `#access_token=...` 绕过查询参数脱敏；redacted 档位保留 scheme/host/path 与非敏感 query。
- 旧历史 pending 期间 `history_add` 返回 `LEGACY_HISTORY_PENDING` 并拒绝写入，Done 通过 `historyError` 提示；`resolve_legacy_history("clear"/"downgrade")` 只处理 pending 期已存在的旧行，处置完成后才恢复新历史写入。
- 降级旧行同样移除 URL/path/fragment/name，仅保留 method/id/status 等最小元数据；不再把 `origin_path_url` 写入降级行。
- v0.2.5 已落库的 metadata 行不追溯改写；新版本只保证新写入与后续降级符合新契约，并在 UI 中以无 URL/name 的安全兜底展示与搜索。`LegacyHistoryDialog` 文案同步说明 metadata 保留的标量与处置动作。
