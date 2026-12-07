param(
  [Parameter(ValueFromRemainingArguments = $true)]
  [string[]] $Command
)

$ErrorActionPreference = "Stop"

if (-not $Command -or $Command.Count -eq 0) {
  throw "Usage: scripts/with-msvc.ps1 <command> [args...]"
}

# 工具链根目录：仓库不记录任何机器私有路径，由 WORKSPACE 环境变量指向。
# 期望的目录结构见 README「环境要求」一节。
$Workspace = $env:WORKSPACE
if (-not $Workspace) {
  throw "WORKSPACE is not set. Run `"setx WORKSPACE <your toolchain dir>`" (then open a new shell) so RUSTUP_HOME/CARGO_HOME/NSIS/MSVC can be located."
}
$Workspace = [IO.Path]::GetFullPath($Workspace)

$env:RUSTUP_HOME = Join-Path $Workspace "rustup"
$env:CARGO_HOME  = Join-Path $Workspace "cargo"
$env:NSIS_PATH   = Join-Path $Workspace "nsis"
$env:TEMP        = Join-Path $Workspace "temp"
$env:TMP         = $env:TEMP
$SigningKey      = Join-Path $Workspace "tauri-keys\apilite.key"
if (Test-Path $SigningKey) {
  $env:TAURI_SIGNING_PRIVATE_KEY = $SigningKey
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
}
New-Item -ItemType Directory -Force -Path $env:TEMP | Out-Null
$env:Path = (Join-Path $Workspace "cargo\bin") + ";" + (Join-Path $Workspace "nsis") + ";" + $env:Path

$vs = Join-Path $Workspace "vs2022-buildtools\VC\Auxiliary\Build\vcvars64.bat"
if (-not (Test-Path $vs)) {
  throw "MSVC environment not found: $vs. Run scripts/install-toolchain.ps1 first."
}

$cmdFile = Join-Path $env:TEMP ("apilite-cmd-" + [guid]::NewGuid().ToString("N") + ".cmd")
$cmdLine = ($Command -join " ")
$content = "@echo off`r`n@call `"$vs`" >nul`r`n@$cmdLine`r`nexit /b %ERRORLEVEL%`r`n"
Set-Content -Path $cmdFile -Value $content -Encoding ASCII

$code = 1
try {
  & cmd.exe /d /c "`"$cmdFile`""
  $code = $LASTEXITCODE
} finally {
  Remove-Item -Path $cmdFile -Force -ErrorAction SilentlyContinue
}
exit $code
