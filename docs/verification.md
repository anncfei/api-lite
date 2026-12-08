# v0.1.2 验证记录

日期：2026-12-07
环境：Windows 11 x64、WebView2 158、Rust 1.94.0、Tauri 2.13.0

## 构建

| 项目 | 结果 |
| --- | --- |
| 安装包 | `release/ApiLite_0.1.2_x64-setup.exe` |
| 大小 | 6,366,585 bytes（6.07 MiB） |
| SHA-256 | `2097D7A3A8EA84589EAE1DE34DFB736DF8036F461F46FB1D6B90595B0FD5BA9F` |
| 签名 | `release/ApiLite_0.1.2_x64-setup.exe.sig`（Tauri minisign） |
| 安装方式 | NSIS per-user，无 UAC；安装目录默认 `%LOCALAPPDATA%\ApiLite` |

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

1. 安装 0.1.1，启动后设置 → 更新 → 检查更新，提示“新版本 v0.1.2”。
2. 点击“下载并安装”，应用退出、安装器接管、自动重启；`apilite.exe` FileVersion/ProductVersion = 0.1.2。
3. UI 显示 `v0.1.2`，不再提示更新。
4. 更新前备份生成：`%APPDATA%\ApiLite\backups\apilite-20261207-095121.db`。
5. 数据保留：collections=1、requests=1、environments=1、history=1。

## UI 0.1.2 验收

- `src` 中 `<select>` 数量为 0；下拉框统一 Radix Select，深/浅主题、键盘导航、勾选正常。
- 默认 `data-font-size="large"`，body 计算字号 14.7px；设置可切小/标准/大/特大并持久化。
- 方法选择切 PATCH、环境选择切“无环境”再恢复“示例环境”，控制台无错误。
- 截图：`shots/installed-012-main.png`、`shots/installed-012-settings.png`、`shots/ui-final.png`。

## 已知限制

- 更新为完整安装包；Tauri Updater 不提供 blockmap/字节级差分。当前包约 6 MB。
- 安装包未做 Windows Authenticode 签名，SmartScreen 会提示。
- 仅 Windows x64；OAuth2 客户端凭证/授权码、证书、HTTP/3、Runner 尚未实现。
- 更新源为静态 `latest.json`，不支持灰度/分渠道。
