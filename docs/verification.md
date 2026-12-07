# v0.1.1 验证记录

日期：2026-12-07
环境：Windows 11 x64、WebView2 158、Rust 1.94.0、Tauri 2.13.0

## 构建

| 项目 | 结果 |
| --- | --- |
| 安装包 | `release/ApiLite_0.1.1_x64-setup.exe` |
| 大小 | 6,346,045 bytes（6.05 MiB） |
| SHA-256 | `3EDE9917926D134965714F85201C8CFA92B4676CA1CA0D45E3F5EBC721AAF0BD` |
| 签名 | `release/ApiLite_0.1.1_x64-setup.exe.sig`（Tauri minisign） |
| 安装方式 | NSIS per-user，`%LOCALAPPDATA%\ApiLite`，无 UAC |

## 自动化测试

| 测试 | 结果 |
| --- | --- |
| `npm run typecheck` | 通过 |
| `npm run test:web` | 10/10 通过（variables 4、curl 3、codegen 3） |
| `npm run test:rust` | 7/7 通过（HTTP header/UTF-8、WS scheme、QuickJS 3、DPAPI） |
| `npm run test:e2e` | 通过（真实安装版窗口，HTTP + WebSocket；`E2E_OK`） |

## 手工链路

- HTTP GET/POST JSON、Query/Headers/Body、重定向、Cookie、SSE、响应 Pretty/Raw/HTML/Hex。
- WebSocket 连接、文本收发、Ping/Pong。
- QuickJS Pre-request/Tests，`pm.test`/Chai 断言、`pm.globals`。
- 环境 secret 落库为 `dpapi:` 前缀密文。
- cURL/HAR/Postman 导入，Postman/cURL 导出，多语言代码生成。
- 安装版请求 `http://127.0.0.1:5901/echo` 返回 200；E2E 随机端口复测通过。

## 更新验收

1. 安装 0.1.0，启动后提示“发现新版本 v0.1.1”。
2. 设置 → 更新 → 检查更新 → 下载并安装。
3. 应用退出、安装器接管、自动重启；`apilite.exe` FileVersion/ProductVersion = 0.1.1。
4. UI 显示 `v0.1.1`，不再提示更新。
5. 更新前备份生成：`%APPDATA%\ApiLite\backups\apilite-20261207-081045.db`。
6. 数据保留：collections=1、requests=1、environments=1、history=1。

## 已知限制

- 更新为完整安装包；Tauri Updater 不提供 blockmap/字节级差分。当前包约 6 MB。
- 安装包未做 Windows Authenticode 签名，SmartScreen 会提示。
- 仅 Windows x64；OAuth2 客户端凭证/授权码、证书、HTTP/3、Runner 尚未实现。
- 更新源为静态 `latest.json`，不支持灰度/分渠道。
