# Changelog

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
