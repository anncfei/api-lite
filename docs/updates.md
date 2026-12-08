# 更新与安装说明

ApiLite 使用 Tauri v2 官方 Updater：Windows 上生成 NSIS 安装包和 `.sig` 签名，客户端读取静态 `latest.json`，校验 minisign 签名后拉起安装器。更新是**完整安装包**，Tauri 官方不提供 blockmap/字节级差分。

## 1. 签名密钥

首次发布前生成一次，之后必须一直使用同一把私钥；私钥丢失后，已安装用户将无法再验证新版本。

下文用 `%WORKSPACE%` 指代 `WORKSPACE` 环境变量指向的工具链根目录（`scripts/with-msvc.ps1` 从该变量读取密钥与工具路径）。

```powershell
npx tauri signer generate -w "$env:WORKSPACE\tauri-keys\apilite.key"
```

- 私钥：`%WORKSPACE%\tauri-keys\apilite.key`（不要提交到 git）
- 公钥：`%WORKSPACE%\tauri-keys\apilite.key.pub`
- 把公钥**内容**填入 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`，不能填路径。
- 构建时设置 `TAURI_SIGNING_PRIVATE_KEY` 为私钥路径或内容；`scripts/with-msvc.ps1` 会在 `%WORKSPACE%\tauri-keys\apilite.key` 存在时自动读取。
- 有密码时设置 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`；本项目当前测试密钥为空密码。
- 备份私钥到离线介质；不要放在仓库、聊天记录或公开网盘。

## 2. 构建产物

```powershell
npm run build
```

产物：

```
src-tauri/target/release/bundle/nsis/ApiLite_<version>_x64-setup.exe
src-tauri/target/release/bundle/nsis/ApiLite_<version>_x64-setup.exe.sig
```

`createUpdaterArtifacts=true` 时 Tauri 才会生成 `.sig`。安装包约 6 MB，per-user 安装（默认目录 `%LOCALAPPDATA%\ApiLite`），不触发 UAC。

## 3. 生成 feed

```powershell
npm run release
# 或只发布已有安装包
npm run release -SkipBuild
```

生成：

```
release/feed/latest.json
release/feed/versions.json
release/feed/ApiLite_<version>_x64-setup.exe
release/feed/ApiLite_<version>_x64-setup.exe.sig
release/archive/...
```

`latest.json` 结构：

```json
{
  "version": "0.1.1",
  "notes": "release notes",
  "pub_date": "2026-12-07T07:50:59Z",
  "platforms": {
    "windows-x86_64": {
      "url": "https://updates.example.com/apilite/ApiLite_0.1.1_x64-setup.exe",
      "signature": "<.sig 文件内容，不是 URL>"
    }
  }
}
```

- `url` 必须是绝对地址；生产必须 HTTPS。
- `signature` 是 `.sig` 文件里的 base64 文本。
- 版本号必须是 SemVer；`pub_date` 为 RFC3339 UTC。
- 客户端只有在 feed 版本高于当前版本时才会更新。

## 4. 本地验证

```powershell
npm run update:server
# feed: http://127.0.0.1:5900/latest.json
```

`src-tauri/tauri.test.conf.json` 覆盖：

```json
{
  "plugins": {
    "updater": {
      "endpoints": ["http://127.0.0.1:5900/latest.json"],
      "dangerousInsecureTransportProtocol": true,
      "windows": { "installMode": "passive" }
    }
  }
}
```

构建测试包：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\with-msvc.ps1 npx tauri build --config src-tauri/tauri.test.conf.json
```

两版本验收：

1. 安装 0.1.0 安装包（`/S` 可静默）。
2. 构建 0.1.1，运行 `npm run release -SkipBuild` 生成 feed。
3. 启动已安装的 0.1.0；设置 → 更新 → 检查更新。
4. 下载并安装；应用应重启为 0.1.1，数据库/环境/历史保留。
5. 检查 `%APPDATA%\ApiLite\backups` 有更新前备份。

## 5. 生产发布

1. 将 `release/feed` 上传到 HTTPS 静态站点（Nginx/S3/OSS/GitHub Releases + 反代）。
2. 修改 `src-tauri/tauri.conf.json`：

```json
"plugins": {
  "updater": {
    "endpoints": ["https://updates.example.com/apilite/latest.json"],
    "windows": { "installMode": "passive" }
  }
}
```

3. 移除 `dangerousInsecureTransportProtocol`（生产只允许 HTTPS）。
4. 每次发布递增版本号，重新构建、签名、生成 feed。
5. 可选：配置 Authenticode 证书，减少 SmartScreen 警告；这与 Tauri 的 minisign 是两套机制。

## 6. 回滚与故障

- 更新前自动备份数据库到 `backups/`；恢复在设置 → 数据 → 备份。
- `allowDowngrades` 默认 true；需要降级时手动运行旧安装包（不会自动回滚）。
- 更新失败常见原因：
  - feed 版本不高于当前；
  - `url` 不是绝对地址或 404；
  - `signature` 填成了 URL/空；
  - 生产用了 HTTP 但没有 `dangerousInsecureTransportProtocol`；
  - 私钥与公钥不匹配；
  - 安装器被 SmartScreen/杀软拦截。
- 更新器日志：`%APPDATA%\ApiLite\logs\`。
- NSIS 安装失败时，可手动运行安装包；用户数据不会被卸载删除。

## 7. 为什么不是字节级增量

Tauri Updater 的 Windows 产物是完整 NSIS 安装包，没有 Electron 的 `.blockmap` 机制。当前包体约 6 MB，完整下载的成本可接受。若要字节级差分，需要额外实现 bsdiff/zstd 补丁、独立替换进程、回滚与签名校验，复杂度和风险显著高于收益；本项目未实现。
