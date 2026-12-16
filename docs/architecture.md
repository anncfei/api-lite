# 架构说明

## 总览

```
┌───────────────────────────── Windows WebView2 ─────────────────────────────┐
│ React 19 + TypeScript + Vite 8 + Tailwind 4                                 │
│  Zustand store ── IPC (invoke/Channel) ── CodeMirror / Radix / sonner        │
└───────────────────────────────┬─────────────────────────────────────────────┘
                                │ Tauri commands / events
┌───────────────────────────────▼─────────────────────────────────────────────┐
│ Rust (Tauri 2.13)                                                           │
│  commands.rs  ──  http.rs (reqwest)   ws.rs (tokio-tungstenite)             │
│       │            │                       │                                │
│       │            └── cookies / scripts.rs (rquickjs)                      │
│       ├── db.rs (rusqlite) ── crypto.rs (DPAPI)                             │
│       ├── state.rs / paths.rs                                              │
│       └── updater / single-instance / window-state / autostart              │
└─────────────────────────────────────────────────────────────────────────────┘
```

不使用本地 HTTP 服务，前后端通过 Tauri IPC 通信，避免端口占用和 localhost 攻击面。流式响应使用 Tauri `Channel<T>`。

## 进程与线程

- Tauri 主进程持有 `AppState`（`DataPaths`、`Db`、`HttpManager`、`WsManager`、版本）。
- HTTP 请求在 Tokio 异步任务中执行，`CancellationToken` 支持取消；响应块通过 Channel 推给前端。
- WebSocket 每条连接一个 Tokio 任务；出站队列 256 条、每连接累计 8 MiB、单条 4 MiB；库层 `max_frame_size`/`max_message_size` 4 MiB，入站每连接 1000 条 / 8 MiB，超限以 `1009` 关闭；入站事件按 200 条 / 256 KiB / 50 ms 批量推送；握手等待可被取消 token 中断。
- QuickJS 脚本运行在 `tauri::async_runtime::spawn_blocking` 中，因为 `rquickjs::Runtime` 不是 `Send`；每次执行新建 Runtime/Context，禁止 `require`/网络，1.5 秒中断 + 64 MB 内存上限。
- SQLite 连接包在 `Arc<Mutex<Connection>>` 中；WAL 模式，退出时 checkpoint，更新前 `VACUUM INTO` 备份；命令层通过 `Db::blocking` 把同步操作放到 `spawn_blocking`，避免阻塞异步运行时。
- 脚本变量持久化走 `variables_apply`：后端在同一数据库锁/事务内合并本次 delta，前端只发送 set/removed，避免并发请求用全量数组互相覆盖；Done 的应用顺序为 runtime 删除 → runtime 设置 → 环境删除 → 环境设置 → 集合 → 全局。

## 前端结构

| 路径 | 职责 |
| --- | --- |
| `src/types.ts` | 与 Rust Serde 对齐的 camelCase 类型 |
| `src/lib/ipc.ts` | 所有 Tauri invoke 封装、Channel 订阅 |
| `src/lib/request.ts` | 把 `RequestDoc` + 变量/环境构建成扁平 `SendArgs`；URL/鉴权/body 预览 |
| `src/lib/variables.ts` | 四级变量优先级、递归解析、动态变量 |
| `src/store.ts` | Zustand 应用状态、发送流程、流式事件归并 |
| `src/lib/curl.ts` / `har.ts` / `postman.ts` | 导入解析 |
| `src/lib/codegen.ts` | cURL/fetch/Python/Go 代码生成 |
| `src/components/*` | 布局、请求编辑器、响应面板、SSE/WS、设置、导入、命令面板 |

## 后端模块

| 文件 | 职责 |
| --- | --- |
| `src-tauri/src/lib.rs` | Builder、插件、setup、命令注册、退出清理 |
| `commands.rs` | IPC 命令边界；校验参数、调用服务 |
| `http.rs` | 请求构建、重定向、Cookie、流式响应、10MB 展示/300MB 硬上限、临时文件、脚本与历史 |
| `ws.rs` | WebSocket 连接管理、帧收发、Ping/Pong、关闭 |
| `scripts.rs` | QuickJS 沙箱、`pm` API、Chai、断言结果 |
| `db.rs` | 表结构、CRUD、设置、历史、备份/恢复/重置 |
| `crypto.rs` | Windows DPAPI `CryptProtectData`/`CryptUnprotectData`，`dpapi:` 前缀 + base64 |
| `models.rs` | 请求/响应/事件/脚本数据的 Serde 模型 |
| `paths.rs` | `%APPDATA%\ApiLite`（开发 `ApiLite-dev`）、临时/日志/备份/恢复标记 |
| `state.rs` | 共享状态 |
| `error.rs` | 统一错误序列化 |

## IPC 契约

命令参数统一使用 Tauri 的 camelCase 映射；Rust 端命令参数名与前端 `invoke` 的 key 必须一致。

关键命令：

```
app_info
collection_list / collection_save(data) / collection_delete
request_list / request_save(data) / request_delete
environment_list / environment_save(data) / environment_delete
settings_get / settings_set(patch)
history_list(query) / history_delete / history_clear
http_send(args, channel) / http_cancel
ws_connect(args, channel) / ws_send / ws_close
script_run(args)
backup_list / backup_restore(name) / backup_create / data_reset
open_folder(kind) / reveal_file(path) / app_restart / app_quit
```

`SendArgs` 是扁平结构（不是嵌套 request）：

```ts
{
  id, method, url,
  headers: [{ key, value }],
  body: { mode, content, contentType, language, fields, form, path, query, variables },
  options: HttpOptions,
  scripts?: { preRequest, tests },
  variables, envVars, collectionVars, globalVars,
  requestSnapshot, saveHistory
}
```

`HttpEvent` 为 tagged enum：`started`、`chunk`、`done`、`error`。`done` 包含 status/headers/body/tempPath/tests/runtime 变量。

## 数据模型

```sql
collections(id, name, description, variables_json, auth_json, created_at, updated_at)
requests(id, collection_id, folder, name, method, url, params_json, headers_json,
         body_json, auth_json, scripts_json, settings_json, created_at, updated_at)
environments(id, name, variables_json, created_at, updated_at)
history(id, method, url, status, duration_ms, request_json, response_json, created_at)
settings(key, value_json)
```

- `environments.variables_json` 与 `collections.data` 中 `secret=true` 的值在落库前用 DPAPI 加密，读取时解密；集合文件夹变量同样处理。
- 历史最多 2000 条，发送成功后写入；流式失败/取消不写入；旧历史迁移处于 pending 时拒绝新历史写入。
- `PRAGMA user_version` 当前 v4；启动顺序迁移，v1→v2 前自动备份到 `backups/pre-v2-*.db`，v2→v3 前备份到 `backups/pre-v3-*.db`；v3→v4 不自动生成敏感备份，已有历史先标记 pending 并由用户显式清空/降级/创建 `pre-v4-sensitive-*`；启动执行 `PRAGMA quick_check`。
- 历史持久化使用独立安全快照；secret 变量解析保留来源/tag，redacted 与 metadata 档位按实际生效 secret 值（含编码变体）脱敏；metadata 只保留非敏感标量，不含 URL/host/path/query/fragment、名称、body、脚本或测试输出，URL fragment 在所有档位移除。
- 恢复备份前先用一致性快照创建 `backups/pre-restore-*.db`，快照失败或备份不可读时不写恢复标记；`pre-restore-*` 与迁移/敏感备份不参与普通备份自动轮转。备份确认由后端统一按损坏、迁移前缀与 `user_version<4` 敏感历史判定。
- 应用内更新在下载安装前创建普通备份，失败即中止；手动安装安装包不会自动备份，需自行备份。
- 示例数据用 `settings.seeded=true` 一次性初始化，删除后不复活。

## 安全

- Tauri `capabilities/default.json` 只开放必要插件权限；CSP 与 `devCsp` 分离。
- WebView 禁用 Node 集成；外部链接通过 opener 打开，Rust 侧维护导航白名单。
- SQL 全部参数化；备份路径做 `..` 穿越检查。
- 脚本沙箱无网络/文件/`require`；导入的脚本默认不启用；用户脚本通过隔离函数作用域执行，无法覆盖内部 secret 读取/收集钩子。
- 日志脱敏；Cookie/secret 不写入日志。
- 更新 minisign 签名强制校验；本地 HTTP 只在测试配置启用。
- 安装包未做 Authenticode 签名，生产应配置证书。

## 弹窗与交互

- 业务弹窗统一使用 `src/components/Modal.tsx`：`size` 档位、`footer` 插槽、`dismissible` 与 `zLevel`；遮罩/关闭/焦点循环仅在组件内实现。
- `src/lib/dialogStack.ts` 维护层栈与页面滚动锁；只有栈顶弹窗响应 Escape、遮罩与 Tab；关闭后恢复触发元素焦点。
- 原生 `window.confirm`/`window.alert` 已移除，统一使用 `ConfirmProvider`/`useConfirm` 的 `confirm`/`notify`；确认请求串行排队，只有确认后才执行破坏性操作。

## 测试

- Rust：`cargo test`，单测覆盖 HTTP/WS 入站与出站预算、取消单终态、WS 连接代次、QuickJS 沙箱、DPAPI、存储迁移/恢复前备份/脱敏/路径白名单。
- 前端：Vitest 单测覆盖 request 构建、store 变量/revision/WS ring、cURL、变量来源与 taint、草稿合并、代码生成与弹窗层栈。
- E2E：`tests/e2e/smoke.mjs` 通过 CDP 连接真实窗口，启动随机端口 HTTP/WS echo 与慢响应服务，验证请求/响应/取消/WS 帧/入站预算/握手取消/环境变量持久化/历史脱敏/恢复演练/变量校验/弹窗焦点与历史清空确认。
- 安装/更新：NSIS 静默安装 + 本地 feed 两版本升级（见 `docs/updates.md`）。
- CI：`.github/workflows/ci.yml` 在 windows-latest 执行 typecheck、前端测试、构建、fmt、clippy -D warnings、Rust 测试。

## 已知取舍

- 更新是完整包，不是字节级差分（Tauri 无 blockmap）。
- 仅 Windows x64；未接入 macOS/Linux 打包。
- 脚本为 `pm` 子集，不支持 `pm.sendRequest`。
- 无云同步/团队协作；数据在 `%APPDATA%`。
