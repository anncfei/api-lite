# ADR-0002：历史记录隐私分级与旧数据迁移

- 状态：已接受（v0.2.2）
- 日期：2026-12-09

## 背景

v0.2.1 的 history 保存完整请求快照，包括 `Authorization`、`Cookie`、API key、URL 中的 token 和请求体。用户会导出/备份数据，明文凭据会随历史一起泄露。

v0.2.3 计划支持历史重放，因此不能简单删除 history；需要在保留可用元数据的同时默认去掉凭据。

## 决策

新增设置 `historyDetailLevel`：

- `redacted`（默认）：保留请求骨架，敏感值打码。
- `metadata`：只保留 method/url/status/duration/size/contentType/tests，不保存 headers/body/response preview。

不提供 `full`。需要完整请求的用户应在发送前手动导出；v0.3 再评估“完整详情 + 加密”的方案。

## 脱敏规则

### 请求头

以下 header 的值替换为 `[REDACTED]`，header 名保留：

```
authorization, proxy-authorization, cookie, set-cookie,
x-api-key, api-key, x-auth-token, x-csrf-token, x-xsrf-token
```

### URL

保留 scheme/host/path，只对 query 中敏感参数的值打码。敏感参数名匹配：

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
- 升级提示：升级前备份可能仍含旧凭据，确认迁移后应删除或妥善保管。

## 影响

- 旧历史打开后敏感值显示为 `[REDACTED]`，部分请求不能直接重放；这是有意的安全取舍。
- `db.rs:history_add`、备份、导出共用 `redact.rs`，避免多处规则漂移。
- 需要 v2→v3 迁移测试，断言 `Authorization`、`Cookie`、API key、URL token、JSON body secret 不出现在新库中。
